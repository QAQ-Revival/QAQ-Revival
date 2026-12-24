'use strict';
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const { execFile } = require('node:child_process');
const { promisify } = require('node:util');

const RECEIPT = 'local-deployment-receipt.json';
const FORMAT = 'QAQ-Revival/local-deployment/1';
const sha = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const location = root => sha(fs.realpathSync.native(root).toLowerCase());
const DIRECTX = ['resources/texconv.exe', 'resources/LICENSE-DirectXTex.txt'];
const component = /^local-components\/(?:xxmi-installer|arknights-tools|efmi-core|efmr|xxmi-runtime-vulkan|wwmi-dx12-qaqr|xxmi-runtime|eff|endfield-hdr|efmi-vulkan|wwmi-dx12|optiscaler|apmi-core)\//;
function eligible(name, original) {
  if (name === 'resources/app/out/main/presets/service.cjs' || DIRECTX.includes(name)) return true;
  if (/(?:^|\/)(?:\.env|\.git|logs?|backups?|userdata|profiles?|savegames?|presets?)(?:\/|$)|\.(?:log|bak|tmp|sav)$/i.test(name)) return false;
  return original.has(name) || component.test(name)
    || /^resources\/app\/out\/(?:main|preload|renderer|shared)\/.+\.(?:[cm]?js|css|html)$/.test(name)
    || /^resources\/app\/out\/(?:shared\/i18n\/locales\/[\w-]+\/[\w-]+\.json|renderer\/\.vite\/manifest\.json|main\/(?:games\/[\w-]+\/)?licenses\/[\w.-]+\.txt|main\/games\/wuwa\/wuwa-dx12-launch\.ps1)$/.test(name);
}

// Bind the digest to this Windows account, not to an editable second hash in the same folder.
// Only a short digest or its DPAPI blob crosses the process boundary. The operator who verifies
// the independent build and runs the deployment tool is trusted, as is the current Windows user.
async function protect(value, open = false, signal) {
  if (process.platform !== 'win32' || typeof value !== 'string' || !/^[a-zA-Z0-9+/=]{1,4096}$/.test(value)) throw Error('DPAPI');
  const script = [
    "$ErrorActionPreference = 'Stop'",
    'Add-Type -AssemblyName System.Security',
    '$bytes = [Convert]::FromBase64String($env:QAQR_RECEIPT_BYTES)',
    "$entropy = [Text.Encoding]::UTF8.GetBytes('QAQ-Revival/local-deployment/1')",
    '$scope = [Security.Cryptography.DataProtectionScope]::CurrentUser',
    '$result = [Security.Cryptography.ProtectedData]::' + (open ? 'Unprotect' : 'Protect') + '($bytes, $entropy, $scope)',
    '[Console]::Write([Convert]::ToBase64String($result))'
  ].join('\n');
  const { stdout } = await promisify(execFile)(
    path.join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    ['-NoProfile', '-NonInteractive', '-Command', script],
    { env: { ...process.env, QAQR_RECEIPT_BYTES: value }, signal, timeout: 15000, windowsHide: true, maxBuffer: 8192 });
  return stdout.trim();
}
const fingerprint = data => Buffer.from(sha(JSON.stringify(data)), 'hex').toString('base64');
module.exports = { RECEIPT, FORMAT, DIRECTX, sha, location, eligible, protect, fingerprint };
