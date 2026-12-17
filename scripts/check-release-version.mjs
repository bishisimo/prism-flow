import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = new URL('../', import.meta.url);
const read = (path) => readFileSync(fileURLToPath(new URL(path, root)), 'utf8');
const tag = process.env.RELEASE_TAG ?? process.argv[2];
// SemVer without build metadata: installer versions must be unambiguous.
const number = '(0|[1-9][0-9]*)';
const identifier = '(?:0|[1-9][0-9]*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)';
const pattern = new RegExp(`^v${number}\\.${number}\\.${number}(?:-${identifier}(?:\\.${identifier})*)?$`);
if (!tag || !pattern.test(tag)) {
  throw new Error('Expected a version tag such as v0.1.0 or v0.2.0-beta.1.');
}

const versions = {
  'package.json': JSON.parse(read('package.json')).version,
  'src-tauri/tauri.conf.json': JSON.parse(read('src-tauri/tauri.conf.json')).version,
  'src-tauri/Cargo.toml': Bun.TOML.parse(read('src-tauri/Cargo.toml')).package.version,
  'src-tauri/Cargo.lock': Bun.TOML.parse(read('src-tauri/Cargo.lock')).package
    .find((entry) => entry.name === 'prism-flow' && !entry.source)?.version,
};
for (const [file, version] of Object.entries(versions)) {
  if (version !== tag.slice(1)) {
    throw new Error(`${file}: version ${version} does not match ${tag}.`);
  }
}
console.log(`Release versions match ${tag}.`);
