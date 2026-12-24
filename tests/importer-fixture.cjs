const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

// The 3DMigoto importers as the smokes need them: a folder as an installation leaves it, the releases GitHub would
// serve, signed with a key of the test, and what a start asks of EFMRLoader. None of these files is ever executed.
const SCRIPTS = { EFMI: 'Core/EFMI/main.ini', WWMI: 'Core/WWMI/WuWa-Model-Importer.ini', GIMI: 'Core/GIMI/main.ini', SRMI: 'Core/SRMI/main.ini', ZZMI: 'Core/ZZMI/main.ini' };
const RUNTIME = 'Synthetic official runtime, never executed';
const CONFIG = '; Synthetic package\r\n[Loader]\r\ntarget = \r\n\r\n[Include]\r\ninclude_recursive = Mods\r\n\r\n[Hunting]\r\nhunting = 2\r\n';
function write(root, files) {
  for (const [relative, bytes] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(root, relative)), { recursive: true });
    fs.writeFileSync(path.join(root, relative), bytes);
  }
}
// "1.5.0" is written as 1.50 in a Core.
const coreFiles = (importer, version) => ({
  [SCRIPTS[importer]]: `global $version = ${version.replace(/\.(\d+)$/, '$1')}\n`, 'ShaderFixes/fixture.txt': version, 'd3dx.ini': CONFIG
});
function installImporter(root, importer, { version = '1.0.0', runtime = RUNTIME, ...files } = {}) {
  write(root, { ...coreFiles(importer, version), 'd3d11.dll': runtime, ...files });
  fs.mkdirSync(path.join(root, 'Mods'), { recursive: true });
  return path.join(root, 'Mods');
}

// Wuthering Waves as far as a start looks at it. Returns the program its path names.
function installWuwa(root) {
  write(root, Object.fromEntries(['Wuthering Waves.exe', 'Client/Binaries/Win64/Client-Win64-Shipping.exe'].map(file => [file, 'Synthetic game, never executed'])));
  return path.join(root, 'Wuthering Waves.exe');
}

function createImporterReleases(runtimeRequire) {
  const AdmZip = runtimeRequire('adm-zip'), { PACKAGES } = runtimeRequire('./out/main/install/official-packages.cjs');
  const { privateKey, publicKey } = crypto.generateKeyPairSync('ec', { namedCurve: 'secp384r1' });
  for (const item of Object.values(PACKAGES)) item.key = publicKey.export({ type: 'spki', format: 'der' }).toString('base64');
  const published = new Map(), requests = [];
  // `feed` leaves the API limited, as GitHub does for anonymous requests, so that only the feed answers.
  function publish(name, version, files, { feed = false } = {}) {
    const zip = new AdmZip();
    for (const [relative, bytes] of Object.entries(files)) zip.addFile(relative, Buffer.from(bytes));
    const bytes = zip.toBuffer(), signature = crypto.sign('sha256', bytes, privateKey).toString('base64');
    published.set(PACKAGES[name].repository, { version, asset: PACKAGES[name].asset.replace('%s', version), bytes, signature, feed });
  }
  // The answer to a request, or null when it is for something else.
  function respond(address) {
    const url = new URL(address), repository = /^\/(?:repos\/)?([^/]+\/[^/]+)\/releases/.exec(url.pathname)?.[1];
    if (!Object.values(PACKAGES).some(item => item.repository === repository)) return null;
    requests.push(url.href);
    const release = published.get(repository);
    if (!release) throw Error('Synthetic GitHub offline');
    const { version, asset, bytes, signature, feed } = release;
    if (url.hostname === 'api.github.com') return feed ? new Response('{}', { status: 403 })
      : Response.json([{ tag_name: 'v' + version, draft: false, body: `## Signature\r\n- ${signature}\r\n`, assets: [{ name: asset }] }]);
    if (url.pathname.endsWith('/releases.atom')) {
      const notes = `<h2>Signature</h2>\n<ul>\n<li>${signature}</li>\n</ul>`.replace(/</g, '&lt;').replace(/>/g, '&gt;');
      return new Response(`<feed><entry><link href="https://github.com/${repository}/releases/tag/v${version}"/><content type="html">${notes}</content></entry></feed>`);
    }
    if (url.pathname.endsWith(`/releases/download/v${version}/${asset}`)) return new Response(bytes, { headers: { 'content-length': String(bytes.length) } });
    return new Response('missing', { status: 404 });
  }
  return { publish, respond, requests };
}

// What a request asks of EFMRLoader. Words for the game and DLLs of other tools can repeat; the id of the request is random.
function loaderRequest({ file, args }) {
  const result = { loader: path.basename(file), arg: [], before: [], with: [] };
  for (let index = 0; index < args.length; index += 2) {
    const name = args[index].replace(/^--/, ''), value = args[index + 1];
    if (Array.isArray(result[name])) result[name].push(value);
    else if (name !== 'request') result[name] = value;
  }
  return result;
}
// The answer of the loader once the game has the runtime.
function answerLoader({ args }) {
  const value = name => args[args.indexOf(name) + 1];
  fs.writeFileSync(path.join(path.dirname(value('--dll')), 'loader-status.json'), JSON.stringify({ request: value('--request'), state: 'loaded', pid: 1 }));
}
module.exports = { installImporter, installWuwa, coreFiles, createImporterReleases, loaderRequest, answerLoader, RUNTIME };
