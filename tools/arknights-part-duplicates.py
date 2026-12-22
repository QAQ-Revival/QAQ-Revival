"""Archive similar version folders in an offline layout-v2 library.

Run scan with a new external directory on the same drive. Review plan.json
and take a verified mods.before.sqlite copy with QAQR closed. Both archive
and rollback require the reviewed plan, its SHA-256 and the profile folder.
Use the Python environment of the Arknights worker.
"""
import argparse
import collections
import hashlib
import json
import os
import re
import sqlite3
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'native/arknights-tools/python'))
from PIL import Image
import preview_groups

FIELDS = ('arknights-part','arknights-folder','arknights-bindings')
PREFIX = re.compile(r'^DISABLED?_',re.I)
SCOPE = 'data/arknights/mods/'


def save(path, value):
    with path.open('x', encoding='utf-8') as f:
        json.dump(value, f, ensure_ascii=False, indent=1)
        f.flush()
        os.fsync(f.fileno())


def read(path):
    return json.loads(path.read_text('utf-8-sig'))


def bindings(raw):
    doc = json.loads(raw)
    if doc['schemaVersion'] == 1:
        return doc['resources']
    if doc['schemaVersion'] != 2:
        raise ValueError('Unsupported binding schema')
    rows = []
    for d in doc['documents']:
        parent = Path(d['relative']).parent
        for item in json.loads(d['content'])['resources']:
            rows.append(dict(item,file=(parent/item['file']).as_posix()))
    return rows


def census(db, library):
    folders = collections.defaultdict(dict)
    for owner,field,value in db.execute("SELECT owner,field,value FROM preferences WHERE owner LIKE ? AND field IN (?,?,?)",
                                        (SCOPE+'%',*FIELDS)):
        folders[owner][field]=value
    groups=collections.defaultdict(list)
    kinds=collections.Counter()
    missing=[]
    for owner, row in folders.items():
        part=row.get('arknights-part','')
        keys=part.split('::')
        if len(keys)!=3 or keys[1] not in ('illustration','dynamic','base','battle'):
            continue
        rel=Path(owner[len(SCOPE):])
        if len(rel.parts)!=4 or rel.is_absolute() or '..' in rel.parts or not row.get('arknights-folder'):
            missing.append(owner)
            continue
        kinds[keys[1]]+=1
        groups[(rel.parent,part)].append((owner,row))
    result=[]
    for (parent,part),entries in groups.items():
        if len(entries)<2:
            continue
        directory=library/parent
        if not directory.is_dir():
            missing.extend(owner for owner,_ in entries)
            continue
        directory=directory.resolve(strict=True)
        if not directory.is_relative_to(library):
            raise ValueError('Linked part directory')
        dirs={p.name.lower():p for p in directory.iterdir() if p.is_dir() and not p.is_symlink() and not p.is_junction()}
        units=[]
        for owner,row in entries:
            tail=owner.rsplit('/',1)[1]
            paths=[dirs[p+tail] for p in ('','disabled_','disable_') if p+tail in dirs]
            if len(paths)!=1:
                missing.append(owner)
                continue
            d=paths[0]
            if int(row['arknights-folder'].split(':')[-1])!=d.stat().st_ino:
                missing.append(owner)
                continue
            if row.get('arknights-bindings'):
                inputs=bindings(row['arknights-bindings'])
            else:
                # Direct, unconverted PNG sets have no binding document.
                inputs=[dict(target=p.name,file=p.name) for p in d.iterdir()
                        if p.is_file() and p.suffix.lower() in ('.png','.skel','.atlas','.json')
                        and p.name.lower().startswith(('illust_char_','front_char_','back_char_','build_char_','dyn_'))]
                if not inputs:
                    missing.append(owner)
                    continue
            units.append(dict(owner=owner,source=str(d),bindings=inputs,enabled=not PREFIX.match(d.name),
                              part=part,folderId=row['arknights-folder'],kind=part.split('::')[1]))
        if len(units)>1:
            if sum(t['enabled'] for t in units)>1:
                raise ValueError('Multiple enabled versions: '+str(parent))
            result.append(units)
    print('counts',dict(kinds),'parts',len(result),'versions',sum(map(len,result)),'missing',len(missing),missing[:2],flush=True)
    return result,missing


def stamp(d):
    records=[]
    for root,dirs,files in os.walk(d):
        for name in sorted(dirs+files):
            path=Path(root)/name
            if path.is_symlink() or path.is_junction():
                raise ValueError('Linked file: '+str(path))
            if name in files:
                s=path.stat()
                records.append((path.relative_to(d).as_posix(),s.st_ino,s.st_size,s.st_mtime_ns))
    return hashlib.sha256(json.dumps(sorted(records)).encode()).hexdigest()


def review(units):
    kind=units[0]['kind']
    selected=[]
    for unit in units:
        pages=preview_groups._sources(unit,kind)
        if not pages:
            continue
        sizes=[]
        for p,_ in pages[1]:
            with Image.open(p) as im:
                sizes.append(im.size)
        unit['sizes']=sizes
        unit['area']=sum(w*h for w,h in sizes)
        selected.append(unit)
    if len(selected)<2:
        return []
    selected.sort(key=lambda r:(-r['area'],not r['enabled'],r['owner']))
    similar=preview_groups.group(dict(kind=kind,versions=selected))
    def describe(u):
        return dict({k:v for k,v in u.items() if k!='bindings'},stamp=stamp(u['source']))
    return [dict(keep=describe(selected[g['base']]),
                 drops=[dict(describe(selected[o['index']]),match=o['match']) for o in g['others']])
            for g in similar['groups']]


def scan(data, archive):
    library=(data/'Arknights/Mods').resolve(strict=True)
    if read(library/'.qaqr-layout.json').get('version')!=2:
        raise ValueError('Expected layout v2')
    db_path=data/'Manager/mods.sqlite'
    db=sqlite3.connect(db_path.as_uri()+'?mode=ro',uri=True)
    try:
        units,missing=census(db,library)
    finally:
        db.close()
    matches=[]
    with ThreadPoolExecutor(5) as pool:
        for i,items in enumerate(pool.map(review,units),1):
            matches.extend(items)
            if i%50==0:
                print('scanned',i,'of',len(units),'groups',len(matches),flush=True)
    plan=dict(library=str(library),matches=matches,missing=missing)
    save(archive/'plan.json',plan)
    print('groups',len(matches),'drop',sum(len(m['drops']) for m in matches),
          'enabled dropped',sum(d['enabled'] for g in matches for d in g['drops']),flush=True)


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f,'sha256').hexdigest()


def validate_source(directory, library, unit):
    if not directory.is_absolute() or not directory.is_relative_to(library) or '..' in directory.parts:
        raise ValueError('Not a library version')
    rel = directory.relative_to(library)
    if len(rel.parts)!=4 or rel.parts[0]!='干员':
        raise ValueError('Not an operator version')
    owner = SCOPE + rel.with_name(PREFIX.sub('',rel.name)).as_posix().lower()
    if owner!=unit['owner'] or unit['enabled'] != (not bool(PREFIX.match(rel.name))):
        raise ValueError('Version identity mismatch')
    return rel


def check_tree(path, root, unit):
    if path.resolve(strict=True)!=path or not path.is_relative_to(root) or not path.is_dir():
        raise ValueError('Unexpected directory: '+str(path))
    if str(path.stat().st_ino)!=unit['folderId'].split(':')[-1] or stamp(path)!=unit['stamp']:
        raise ValueError('Changed since scan: '+str(path))


def check_profile(profile, dropped):
    config=read(profile/'config.json')
    group='arknights'
    protected=[]
    for category in ('pinnedMods','modOrders'):
        protected.extend(str(k).lower() for v in (config.get(category) or {}).values() if isinstance(v,list) for k in v)
    for v in ((config.get('markedMods') or {}).get(group) or {}).values():
        protected.extend(k.lower() for k in v)
    for file,key in [('presets.json','presetsByGame'),('overlay-quick-restore.json','games')]:
        if (profile/file).exists():
            section=(read(profile/file).get(key) or {}).get(group) or {}
            if section:
                protected.append(json.dumps(section,ensure_ascii=False).lower())
    if any(name in entry for name in dropped for entry in protected):
        raise ValueError('An archived version is referenced in a preset, mark, order or pin')


def prepare(data,archive,plan,undo):
    library=(data/'Arknights/Mods').resolve(strict=True)
    if (Path(plan['library']) != library or read(library/'.qaqr-layout.json')['version']!=2 or
            archive.is_relative_to(data.parent) or archive.stat().st_dev!=library.stat().st_dev):
        raise ValueError('Expected layout-v2 library and external archive on the same drive')
    package=archive/'versions'
    if undo:
        if package.resolve(strict=True)!=package:
            raise ValueError('Unexpected archive root')
    else:
        package.mkdir()
    seen=set()
    moves=[]
    for group in plan['matches']:
        keep=group['keep']
        target=Path(keep['source'])
        validate_source(target,library,keep)
        check_tree(target,library,keep)
        if keep['owner'] in seen:
            raise ValueError('Repeated keeper')
        seen.add(keep['owner'])
        for item in group['drops']:
            source=Path(item['source'])
            relative=validate_source(source,library,item)
            if (item['enabled'] or source.parent!=target.parent or item['part']!=keep['part'] or
                    item['area']>keep['area'] or item['owner'] in seen):
                raise ValueError('Invalid duplicate: '+str(source))
            seen.add(item['owner'])
            stored=package/relative
            if not undo:
                stored.parent.mkdir(parents=True,exist_ok=True)
            for p in (source.parent,stored.parent):
                if p.resolve(strict=True)!=p:
                    raise ValueError('Linked folder: '+str(p))
            before,after=(stored,source) if undo else (source,stored)
            if os.path.lexists(after):
                raise FileExistsError(after)
            check_tree(before,package if undo else library,item)
            moves.append((before,after,item,keep))
    return moves


def transfer(data,archive,planfile,checksum,profile,undo):
    # No content is unlinked. The folders keep their file IDs, and the
    # corresponding database rows stay together under a recoverable owner.
    if planfile.parent != archive or digest(planfile)!=checksum.lower():
        raise ValueError('Plan checksum mismatch')
    plan=read(planfile)
    if not undo:
        check_profile(profile,{'›'.join(d['owner'].split('/')[-2:]) for g in plan['matches'] for d in g['drops']})
    dbfile=data/'Manager/mods.sqlite'
    if not dbfile.is_file() or not (archive/'mods.before.sqlite').is_file():
        raise ValueError('Missing database or backup')
    db=sqlite3.connect(dbfile.as_uri()+'?mode=rw',uri=True,timeout=1,isolation_level=None)
    db.execute('PRAGMA locking_mode=EXCLUSIVE')
    db.execute('BEGIN EXCLUSIVE')
    moves_done=[]
    tables=('preferences','archive')
    def field(owner,name):
        row=db.execute('SELECT value FROM preferences WHERE owner=? AND field=?',(owner,name)).fetchone()
        return row[0] if row else None
    try:
        moves=prepare(data,archive,plan,undo)
        path=archive/('undo.jsonl' if undo else 'forward.jsonl')
        with path.open('x',encoding='utf-8') as journal:
            for src,dst,item,keep in moves:
                owner=item['owner']
                archived='arknights-dedup/'+checksum.lower()+'/'+hashlib.sha256(owner.encode()).hexdigest()
                old,new=(archived,owner) if undo else (owner,archived)
                for current,u in ((old,item),(keep['owner'],keep)):
                    if field(current,'arknights-folder')!=u['folderId'] or field(current,'arknights-part')!=u['part']:
                        raise ValueError('Changed version: '+current)
                if not undo and db.execute('SELECT 1 FROM bindings WHERE owner=?',(owner,)).fetchone():
                    raise ValueError('Version has shortcut bindings')
                for table in tables:
                    if db.execute('SELECT 1 FROM '+table+' WHERE owner=?',(new,)).fetchone():
                        raise ValueError('Occupied metadata: '+new)
                    db.execute('UPDATE '+table+' SET owner=? WHERE owner=?',(new,old))
                journal.write(json.dumps([str(src),str(dst),old,new],ensure_ascii=False)+'\n')
                journal.flush()
                src.rename(dst)
                moves_done.append((src,dst))
            os.fsync(journal.fileno())
        for src,dst,item,keep in moves:
            check_tree(dst,Path(plan['library']) if undo else archive,item)
            if os.path.lexists(src) or not Path(keep['source']).is_dir():
                raise ValueError('Move verification failed')
        db.execute('COMMIT')
    except BaseException:
        if db.in_transaction:
            db.execute('ROLLBACK')
            for src,dst in reversed(moves_done):
                if not os.path.lexists(src):
                    dst.rename(src)
        raise
    finally:
        db.close()
    print('Restored' if undo else 'Archived',len(moves),'from',len(plan['matches']),'groups')


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('action',choices=['scan','archive','rollback'])
    parser.add_argument('data',type=Path)
    parser.add_argument('archive',type=Path)
    parser.add_argument('--profile',type=Path)
    parser.add_argument('--plan',type=Path)
    parser.add_argument('--checksum')
    args=parser.parse_args()
    data=args.data.resolve(strict=True)
    archive=args.archive.resolve(strict=True)
    if args.action=='scan':
        scan(data,archive)
    else:
        if not args.profile or not args.checksum or not args.plan:
            parser.error('Expected --profile, --plan and --checksum')
        transfer(data,archive,args.plan.resolve(strict=True),args.checksum,args.profile.resolve(strict=True),args.action=='rollback')
