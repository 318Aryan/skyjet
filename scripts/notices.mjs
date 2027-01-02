// node scripts/notices.mjs : writes THIRD-PARTY-NOTICES.txt from what is really compiled in, and fails on a licence nobody has reviewed.
// The file in the repository is the one for Windows. The Mac package writes its own while it is built.
import { execFileSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

const mac = process.platform === 'darwin'
const root = join(import.meta.dirname, '..')
const OK = new Set(['MIT', 'MIT-0', 'Apache-2.0', 'BSD-2-Clause', 'BSD-3-Clause', 'ISC', 'Zlib', '0BSD', 'Unlicense', 'CC0-1.0', 'Unicode-3.0', 'IJG', 'MPL-2.0', 'BSL-1.0', 'Apache-2.0 WITH LLVM-exception'])
/** Every AND part must be accepted, and at least one side of every OR. */
const accepted = (e) => e.replace(/[()]/g, ' ').split(/\s+AND\s+/).every((p) => p.split(/\s+OR\s+|\s*\/\s*/).some((l) => OK.has(l.trim())))

const meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', mac ? 'aarch64-apple-darwin' : 'x86_64-pc-windows-msvc'], { cwd: root, maxBuffer: 1 << 28 }))
const pkgs = new Map(meta.packages.map((p) => [p.id, p])), nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]))
const seen = new Set(), todo = [...meta.workspace_members]
while (todo.length) {
  const id = todo.pop()
  if (seen.has(id)) continue
  seen.add(id)
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) todo.push(d.pkg)
}
const list = [...seen].filter((id) => !meta.workspace_members.includes(id)).map((id) => pkgs.get(id)).map((p) => ({ name: p.name, version: p.version, licence: p.license ?? 'see file', url: p.repository ?? `https://crates.io/crates/${p.name}`, dir: dirname(p.manifest_path) }))
const ui = JSON.parse(readFileSync(join(root, 'ui/package.json')))
const npm = new Set(), more = Object.keys(ui.dependencies)
const from = new Map(more.map((n) => [n, join(root, 'ui/node_modules', n)]))
while (more.length) {
  const n = more.pop(), dir = from.get(n)
  if (npm.has(n)) continue
  npm.add(n)
  const p = JSON.parse(readFileSync(join(dir, 'package.json')))
  list.push({ name: n, version: p.version, licence: p.license, url: `https://www.npmjs.com/package/${n}`, dir })
  for (const d of Object.keys(p.dependencies ?? {})) {
    // pnpm keeps a package's own dependencies beside it.
    const beside = join(readdirReal(dir), '..', ...(n.startsWith('@') ? ['..'] : []), d)
    from.set(d, existsSync(beside) ? beside : join(root, 'ui/node_modules', d)); more.push(d)
  }
}
function readdirReal(d) { return execFileSync(process.execPath, ['-p', `require('fs').realpathSync(${JSON.stringify(d)})`]).toString().trim() }

// Compiled into the prebuilt sherpa-onnx library, so cargo cannot see them.
const inside = [
  ['ONNX Runtime', 'MIT', 'https://github.com/microsoft/onnxruntime'], ['sherpa-onnx', 'Apache-2.0', 'https://github.com/k2-fsa/sherpa-onnx'],
  ['kaldi-native-fbank', 'Apache-2.0', 'https://github.com/csukuangfj/kaldi-native-fbank'], ['kaldi-decoder', 'Apache-2.0', 'https://github.com/k2-fsa/kaldi-decoder'],
  ['OpenFst', 'Apache-2.0', 'https://www.openfst.org'], ['kaldifst', 'Apache-2.0', 'https://github.com/k2-fsa/kaldifst'],
  ['kaldi_native_io', 'Apache-2.0', 'https://github.com/csukuangfj/kaldi_native_io'], ['utf8proc', 'MIT', 'https://github.com/JuliaStrings/utf8proc'], ['JSON for Modern C++', 'MIT', 'https://github.com/nlohmann/json'],
  ['simple-sentencepiece', 'Apache-2.0', 'https://github.com/pkufool/simple-sentencepiece'],
  ['kaldi-hmm-gmm', 'Apache-2.0', 'https://github.com/csukuangfj/kaldi-hmm-gmm'], ['hclust-cpp', 'BSD-2-Clause', 'https://github.com/csukuangfj/hclust-cpp'],
  ['Eigen', 'MPL-2.0', 'https://gitlab.com/libeigen/eigen'], ['KISS FFT', 'BSD-3-Clause', 'https://github.com/mborgerding/kissfft'],
]
const also = [
  ['Rust standard library', 'MIT OR Apache-2.0', 'https://github.com/rust-lang/rust'], ['SQLite', 'public domain', 'https://www.sqlite.org'],
  ...(mac ? [] : [['Microsoft Edge WebView2 loader', 'BSD-3-Clause', 'https://www.nuget.org/packages/Microsoft.Web.WebView2']]),
]
const bad = list.filter((p) => !accepted(p.licence))
if (bad.length) { console.error('Review these licences first:\n' + bad.map((p) => `  ${p.name} ${p.version}: ${p.licence}`).join('\n')); process.exit(1) }

list.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version))
const texts = new Map()
for (const p of list) for (const f of readdirSync(p.dir)) if (/^(licen[cs]e|copying|notice|copyright)/i.test(f) && !/\.(rs|json)$/.test(f)) {
  let t; try { t = readFileSync(join(p.dir, f), 'utf8').replace(/\r\n/g, '\n').trim() } catch { continue }
  texts.set(t, [...(texts.get(t) ?? []), `${p.name} ${p.version}`])
}
// Texts that do not come with the package. The file name says whose text it is.
const extra = join(root, 'scripts/licences')
for (const f of [...readdirSync(extra), ...(mac ? readdirSync(join(extra, 'mac')).map((f) => `mac/${f}`) : [])].filter((f) => f.endsWith('.txt'))) {
  const t = readFileSync(join(extra, f), 'utf8').replace(/\r\n/g, '\n').trim(), name = f.replace(/^mac\/|\.txt$/g, '')
  texts.set(t, [...(texts.get(t) ?? []), name])
}
const covered = new Set([...texts.values()].flat())
// block2, dispatch2 and all of objc2-* come from the repository of objc2.
const bare = list.filter((p) => !covered.has(`${p.name} ${p.version}`) && !(covered.has('objc2') && /^(block2|dispatch2|objc2-.*)$/.test(p.name)) && !covered.has(p.name) && !covered.has(p.name.replace(/-(sys|macros)$/, '')))
if (bare.length) { console.error('Add the licence text to scripts/licences: ' + bare.map((p) => `${p.name} ${p.version}`).join(', ')); process.exit(1) }
const models = JSON.parse(readFileSync(join(root, 'scripts/models.json')))
const line = '='.repeat(78)
writeFileSync(join(root, 'THIRD-PARTY-NOTICES.txt'), [
  'Skyjet is MIT licensed. It includes the open-source software listed here, each under its own licence.',
  'Source code of every component, including those under MPL-2.0, is available at the address shown.', '',
  ...list.map((p) => `${p.name} ${p.version}  [${p.licence}]  ${p.url}`), '',
  'Inside the sherpa-onnx speech library:', ...inside.map(([n, l, u]) => `${n}  [${l}]  ${u}`), '',
  'Also compiled in:', ...also.map(([n, l, u]) => `${n}  [${l}]  ${u}`), '',
  'Speech models, downloaded by the user during setup and not part of Skyjet:', ...models.map((m) => `${m.name}  [${m.licence}]  ${m.url}`), '',
  ...[...texts].flatMap(([t, who]) => [line, who.join(', '), line, t, '']),
].join('\n'))
console.log(`${list.length} packages, ${texts.size} licence texts`)
