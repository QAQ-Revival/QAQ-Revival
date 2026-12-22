"""Archive similar version folders in an offline layout-v2 library.

Run scan with a new external directory on the same drive. Review plan.json
and take a verified mods.before.sqlite copy with QAQR closed. Both archive
and rollback require the reviewed plan, its SHA-256 and the profile folder.
Use game-scan --game <exe> to include both the PC baseline and Android
signatures even on parts containing only one Mod. Active changes require
--include-active and a reviewed plan. Use the Arknights worker environment.
"""
import argparse
import collections
import hashlib
import json
import os
import re
import sqlite3
import sys
from concurrent.futures import ThreadPoolExecutor, ProcessPoolExecutor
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


def census(db, library, include_single=False):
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
        story = len(keys)==1 and part.startswith('avg/characters/') and part.endswith('.ab')
        if not story and (len(keys)!=3 or keys[1] not in ('illustration','dynamic','base','battle')):
            continue
        rel=Path(owner[len(SCOPE):])
        if len(rel.parts)!=4 or rel.is_absolute() or '..' in rel.parts or not row.get('arknights-folder'):
            missing.append(owner)
            continue
        kinds['story' if story else keys[1]]+=1
        groups[(rel.parent,part)].append((owner,row))
    result=[]
    for (parent,part),entries in groups.items():
        if not include_single and len(entries)<2:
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
                              part=part,folderId=row['arknights-folder'],kind='story' if '::' not in part else part.split('::')[1]))
        if units and (include_single or len(units)>1):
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
    groups=[]
    for group in similar['groups']:
        keep=selected[group['base']]
        others=group['others']
        # Preserve a strict superset of animations, even when that version
        # packs the very same tiles into a smaller sheet with less padding.
        if len(others)==1 and others[0].get('motion')=='right':
            peer=selected[others[0]['index']]
            groups.append(dict(keep=dict(describe(peer),activate=keep['enabled']),
                               drops=[dict(describe(keep),match='repacked',motion='subset')]))
            continue
        others=[o for o in others if o.get('motion')!='right']
        if not others:
            continue
        drops=[dict(describe(selected[o['index']]),match=o['match']) for o in others]
        # If a pair has equally large paintings, prefer the one that also
        # carries its edit through to the secondary picture. Never reverse
        # a multi-way match (similarity is not transitive).
        if kind=='illustration' and len(others)==1 and keep['area']==drops[0]['area']:
            peer=selected[others[0]['index']]
            if prefer_companion(keep,peer):
                drops=[dict(describe(keep),match=others[0]['match'])]
                keep=dict(peer,activate=keep['enabled'])
        if any(d['enabled'] for d in drops):
            keep=dict(keep,activate=True)
        groups.append(dict(keep=describe(keep),drops=drops))
    return groups


def prefer_companion(keep,peer):
    import stock
    main=preview_groups._sources(keep,'illustration')[0][0][0]
    aux=main[:-4]+'b.png'
    def secondary(unit):
        return next((Path(unit['source'])/row['file'] for row in unit['bindings']
                     if preview_groups.normalized(row['target'])==aux),None)
    first,second=secondary(keep),secondary(peer)
    if not first or not second:
        return False
    with Image.open(first) as a, Image.open(second) as b:
        return (stock.matches(keep['part'].split('::')[0],aux,stock.pixels(a)) and
                not preview_groups._match(a.convert('RGBA'),b.convert('RGBA'),False,False))


def auxiliary_changes(unit, original, names):
    """The main image alone cannot establish that a Mod is redundant with stock."""
    import stock
    from worker import texture_image
    paths={preview_groups.normalized(row['target']):Path(unit['source'])/row['file']
           for row in unit['bindings']}
    pairs=preview_groups.companions([dict(key=k,file=p,bundle='part') for k,p in paths.items()])
    masks={pair[0] for pair in pairs.values()}
    changed=[]
    for key,path in paths.items():
        if key in names or not key.endswith('.png') or path in masks:
            continue
        with Image.open(path) as raw:
            if stock.matches(unit['part'].split('::')[0],key,stock.pixels(raw)):
                continue
        rec=original.get(key)
        if rec and rec['kind']=='texture' and not rec.get('alphaAmbiguous'):
            ref=texture_image(rec,bool(rec.get('alphaObject'))).convert('RGBA')
            page=preview_groups._page((path,pairs.get(path)))
            if preview_groups._match(page,ref,False,unit['kind']!='illustration'):
                continue
        changed.append(key)
    return changed


def original_match(unit, original, cache):
    """Compare one version to the actual game part, including shared scripts."""
    import stock
    from worker import texture_image
    kind=unit['kind']
    inputs=preview_groups._sources(unit,kind)
    if not inputs:
        return None
    (names,_),pages=inputs
    logical=unit['part'].split('::')[0]
    directory=Path(unit['source'])
    scripts=True
    android=True
    widths=[]
    for row in unit['bindings']:
        key=preview_groups.normalized(row['target'])
        file=directory/row['file']
        if key.endswith('.png'):
            with Image.open(file) as img:
                signature=stock.pixels(img)
        else:
            signature=digest(file)
            record=original.get(key)
            if record is None or record['kind']!='spine':
                return None
            raw=record['object'].read().m_Script
            if isinstance(raw,str):
                raw=raw.encode('utf-8','surrogateescape')
            scripts &= hashlib.sha256(raw).hexdigest()==signature
        android &= stock.matches(logical,key,signature)
    if not android and not scripts:
        return None
    matches=[]
    for key,info in zip(names,pages):
        record=original.get(key)
        if not record or record['kind']!='texture' or record.get('alphaAmbiguous'):
            return None
        if key not in cache:
            cache[key]=texture_image(record,bool(record.get('alphaObject'))).convert('RGBA')
        base=cache[key]
        image=preview_groups._page(info)
        widths.append([image.size,base.size])
        if not android:
            if image.width>base.width or image.height>base.height:
                return None
            match=preview_groups._match(image,base,False,kind in ('battle','base'))
            if not match:
                return None
            matches.append(match)
    if not android and auxiliary_changes(unit,original,names):
        return None
    return dict(reason='android' if android else ('pc' if all(m=='same' for m in matches) else 'pc-near'),
                sizes=widths)


def inspect_bundle(job):
    import worker
    logical,path,parts=job
    found,errors=[],[]
    try:
        records=worker.bundle_records(path)[0]
        original={}
        for record in records:
            key=preview_groups.normalized(record['target'])
            original[key]=None if key in original else record
    except Exception as ex:
        return [],[(logical,str(ex)[:150])]
    for versions in parts:
        cache={}
        for unit in versions:
            try:
                match=original_match(unit,original,cache)
                if match:
                    found.append(dict(owner=unit['owner'],bundle=logical,**match))
            except Exception as ex:
                errors.append((unit['owner'],str(ex)[:150]))
    return found,errors


def game_scan(data,archive,game):
    from pc_layout import requested_bundles,game_roots
    library=(data/'Arknights/Mods').resolve(strict=True)
    if read(library/'.qaqr-layout.json').get('version')!=2:
        raise ValueError('Expected layout v2')
    dbfile=data/'Manager/mods.sqlite'
    if Path(str(dbfile)+'-wal').exists() and Path(str(dbfile)+'-wal').stat().st_size:
        raise ValueError('Close QAQR first')
    db=sqlite3.connect(dbfile.as_uri()+'?mode=ro&immutable=1',uri=True)
    try:
        units,missing=census(db,library,True)
    finally:
        db.close()
    by_bundle=collections.defaultdict(list)
    for group in units:
        by_bundle[group[0]['part'].split('::')[0]].append(group)
    paths=dict(requested_bundles(game_roots(str(game)),list(by_bundle)))
    jobs=[(name,paths[name],parts) for name,parts in by_bundle.items() if name in paths]
    result=dict(library=str(library),missing=missing,game=str(game),unresolved=sorted(by_bundle.keys()-paths.keys()),
                originals=[],errors=[],matches=[])
    print('bundles',len(jobs),'versions',sum(map(len,units)),flush=True)
    with ProcessPoolExecutor(5) as pool:
        for i,(found,errors) in enumerate(pool.map(inspect_bundle,jobs),1):
            result['originals'].extend(found)
            result['errors'].extend(errors)
            if i%50==0:
                print('checked',i,'original matches',len(result['originals']),'errors',len(result['errors']),flush=True)
    save(archive/'originals.json',result)
    plan_game(data,archive,result,units,paths)


def plan_game(data,archive,result,units,paths):
    stock={r['owner']:r for r in result['originals']}
    peers=[]
    for versions in units:
        regular=[]
        drops=[]
        for u in versions:
            if u['owner'] not in stock:
                regular.append(u)
                continue
            ref=stock[u['owner']]
            u['sizes']=[s[0] for s in ref['sizes']]
            u['area']=sum(w*h for w,h in u['sizes'])
            drops.append(dict({k:v for k,v in u.items() if k!='bindings'},
                              match=ref['reason'],stamp=stamp(u['source'])))
        if drops:
            bundle=versions[0]['part'].split('::')[0]
            file=paths[bundle]
            st=file.stat()
            keep=dict(game=True,part=versions[0]['part'],bundle=bundle,source=str(file),
                      fileStamp=[st.st_ino,st.st_size,st.st_mtime_ns],sizes=[s[1] for s in stock[drops[0]['owner']]['sizes']])
            result['matches'].append(dict(keep=keep,drops=drops))
        if len(regular)>1:
            peers.append(regular)
    with ThreadPoolExecutor(5) as pool:
        for matches in pool.map(review,peers):
            result['matches'].extend(matches)
    save(archive/'plan.json',result)
    all_drops=[d for g in result['matches'] for d in g['drops']]
    print('drops',collections.Counter(d['match'] for d in all_drops),'enabled',sum(d['enabled'] for d in all_drops))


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
    if len(rel.parts)!=4 or not (rel.parts[0]=='干员' or
            (rel.parts[0]=='NPC' and unit['part'].startswith('avg/characters/'))):
        raise ValueError('Not an operator or NPC version')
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


def prepare(data,archive,plan,undo,include_active):
    library=(data/'Arknights/Mods').resolve(strict=True)
    if (Path(plan['library']) != library or read(library/'.qaqr-layout.json')['version']!=2 or
            archive.is_relative_to(data.parent) or archive.stat().st_dev!=library.stat().st_dev):
        raise ValueError('Expected layout-v2 library and external archive on the same drive')
    current={}
    if not undo and plan.get('game'):
        from pc_layout import game_roots,requested_bundles
        bundles={g['keep']['bundle'] for g in plan['matches'] if g['keep'].get('game')}
        current=dict(requested_bundles(game_roots(plan['game']),bundles))
    package=archive/'versions'
    if undo:
        if package.resolve(strict=True)!=package:
            raise ValueError('Unexpected archive root')
    else:
        package.mkdir()
    seen=set()
    moves=[]
    switches=[]
    for group in plan['matches']:
        keep=group['keep']
        target=Path(keep['source'])
        game=bool(keep.get('game'))
        if game:
            if not undo:
                st=target.stat()
                if (current.get(keep['bundle'])!=target or not target.is_file() or
                        [st.st_ino,st.st_size,st.st_mtime_ns]!=keep['fileStamp']):
                    raise ValueError('Original bundle changed: '+str(target))
        else:
            validate_source(target,library,keep)
            if keep.get('activate'):
                if not include_active or keep['enabled'] or not any(d['enabled'] for d in group['drops']):
                    raise ValueError('Unexpected change of active version')
                live=target.with_name(PREFIX.sub('',target.name))
                src,dst=(live,target) if undo else (target,live)
                if live==target or os.path.lexists(dst):
                    raise ValueError('Occupied keeper path')
                check_tree(src,library,keep)
                switches.append((src,dst))
            else:
                check_tree(target,library,keep)
            if keep['owner'] in seen:
                raise ValueError('Repeated keeper')
            seen.add(keep['owner'])
        for item in group['drops']:
            source=Path(item['source'])
            relative=validate_source(source,library,item)
            if game:
                invalid=(item['part'].split('::')[0]!=keep['bundle'] or
                         item['match'] not in ('pc','android','pc-near'))
            else:
                subset=item['match']=='repacked' and item.get('motion')=='subset'
                invalid=(source.parent!=target.parent or item['part']!=keep['part'] or
                         (not subset and item['area']>keep['area']))
            if item['enabled']:
                if not include_active or (not game and not keep.get('activate')):
                    raise ValueError('Active version was not approved')
                active=[p for p in source.parent.iterdir() if p.is_dir() and not PREFIX.match(p.name) and not p.name.startswith('.')]
                expected=([live] if not game else []) if undo else [source]
                if active!=expected:
                    raise ValueError('Part selection has changed: '+str(source.parent))
            if (invalid or item['part']!=keep['part'] or item['owner'] in seen):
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
    return moves,switches


def transfer(data,archive,planfile,checksum,profile,undo,include_active=False):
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
        moves,switches=prepare(data,archive,plan,undo,include_active)
        path=archive/('undo.jsonl' if undo else 'forward.jsonl')
        with path.open('x',encoding='utf-8') as journal:
            for src,dst,item,keep in moves:
                owner=item['owner']
                archived='arknights-dedup/'+checksum.lower()+'/'+hashlib.sha256(owner.encode()).hexdigest()
                old,new=(archived,owner) if undo else (owner,archived)
                owners=[(old,item)]
                if not keep.get('game'):
                    owners.append((keep['owner'],keep))
                for current,u in owners:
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
            for src,dst in switches:
                journal.write(json.dumps([str(src),str(dst),'switch'],ensure_ascii=False)+'\n')
                journal.flush()
                src.rename(dst)
                moves_done.append((src,dst))
            os.fsync(journal.fileno())
        for src,dst,item,keep in moves:
            check_tree(dst,Path(plan['library']) if undo else archive,item)
            target=Path(keep['source'])
            if keep.get('activate') and not undo:
                target=target.with_name(PREFIX.sub('',target.name))
            if os.path.lexists(src) or (not keep.get('game') and not target.is_dir()):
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
    parser.add_argument('action',choices=['scan','game-scan','archive','rollback'])
    parser.add_argument('--game',type=Path)
    parser.add_argument('--include-active',action='store_true')
    parser.add_argument('data',type=Path)
    parser.add_argument('archive',type=Path)
    parser.add_argument('--profile',type=Path)
    parser.add_argument('--plan',type=Path)
    parser.add_argument('--checksum')
    args=parser.parse_args()
    data=args.data.resolve(strict=True)
    archive=args.archive.resolve(strict=True)
    if args.action=='game-scan':
        if not args.game:
            parser.error('Expected --game')
        game_scan(data,archive,args.game.resolve(strict=True))
    elif args.action=='scan':
        scan(data,archive)
    else:
        if not args.profile or not args.checksum or not args.plan:
            parser.error('Expected --profile, --plan and --checksum')
        transfer(data,archive,args.plan.resolve(strict=True),args.checksum,args.profile.resolve(strict=True),
                 args.action=='rollback',args.include_active)
