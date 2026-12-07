// `npm run release -- 0.2.0`: set the version, write the changelog entry, commit and tag. Never pushes.
// `node scripts/release.mjs --check v0.2.0`: what the release workflow checks before building.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const CONF = 'desktop/src-tauri/tauri.conf.json';
// Every place the version is written down, with the text just before it. The web app reads CONF.
const VERSIONS = [
  [CONF, /("version":\s*")([^"]+)/],
  ['desktop/src-tauri/Cargo.toml', /(^version\s*=\s*")([^"]+)/m],
  ['desktop/src-tauri/Cargo.lock', /(name = "bloop-desktop"\r?\nversion = ")([^"]+)/],
];
const CHANGELOG = 'CHANGELOG.md';

const read = (root, file) => readFileSync(join(root, file), 'utf8');

function compare(a, b) {
  const [x, y] = [a, b].map((v) => v.split('.').map(Number));
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2];
}

export const currentVersion = (root) => JSON.parse(read(root, CONF)).version;

/** Moves what is under "Unreleased" below a heading for this version. */
export function addRelease(changelog, version, date, fallback = []) {
  const text = changelog.replace(/\r\n/g, '\n');
  const start = text.indexOf('## Unreleased\n');
  if (start < 0) throw new Error(`${CHANGELOG} needs a "## Unreleased" heading.`);
  const body = text.slice(start + '## Unreleased\n'.length);
  const end = body.search(/^## /m);
  const notes =
    (end < 0 ? body : body.slice(0, end)).trim() ||
    (fallback.length ? fallback : ['Small fixes.']).map((line) => `- ${line}`).join('\n');
  const older = end < 0 ? '' : `\n${body.slice(end)}`;
  return `${text.slice(0, start)}## Unreleased\n\n## ${version} - ${date}\n\n${notes}\n${older}`;
}

export function release(version, root, today = new Date().toISOString().slice(0, 10)) {
  const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trim();
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version ?? '')) {
    throw new Error('Usage: npm run release -- 0.2.0  (three numbers, no "v")');
  }
  const current = currentVersion(root);
  if (compare(version, current) < 0) {
    throw new Error(`${version} is older than the current version ${current}.`);
  }
  if (git('status', '--porcelain')) throw new Error('Commit or undo your other changes first.');
  if (git('tag', '--list', `v${version}`)) throw new Error(`v${version} already exists.`);

  // Work out every file before writing any, so a failure changes nothing.
  const files = VERSIONS.map(([file, pattern]) => {
    const text = read(root, file);
    if (!pattern.test(text)) throw new Error(`No version found in ${file}.`);
    return [file, text.replace(pattern, (_, before) => before + version)];
  });
  const last = git('tag', '--list', 'v*', '--sort=-version:refname').split('\n')[0];
  const subjects = last ? git('log', '--format=%s', `${last}..HEAD`).split('\n').filter(Boolean) : [];
  const old = existsSync(join(root, CHANGELOG))
    ? read(root, CHANGELOG)
    : '# Changelog\n\n## Unreleased\n';
  files.push([CHANGELOG, addRelease(old, version, today, subjects)]);

  for (const [file, text] of files) writeFileSync(join(root, file), text);
  git('add', '--', ...files.map(([file]) => file));
  git('commit', '-m', `Release ${version}`);
  git('tag', '-a', `v${version}`, '-m', `bloop ${version}`);
}

/** Reasons the release workflow would produce a broken release. */
export function problems(tag, root, env = process.env) {
  const conf = JSON.parse(read(root, CONF));
  const updater = conf.plugins?.updater ?? {};
  const found = [];
  if (tag !== `v${conf.version}`) {
    found.push(`Tag ${tag} does not match version ${conf.version}. Use npm run release.`);
  }
  if (!updater.pubkey || updater.pubkey.startsWith('REPLACE_')) {
    found.push(`The updater public key is missing in ${CONF}.`);
  }
  if (!updater.endpoints?.length || updater.endpoints.some((u) => u.includes('OWNER/REPO'))) {
    found.push(`Replace OWNER/REPO in ${CONF} with your GitHub repository.`);
  }
  if (!env.VITE_SIGNAL_HOST) found.push('The VITE_SIGNAL_HOST repository variable is not set.');
  if (env.HAS_SIGNING_KEY !== 'true') {
    found.push('The TAURI_SIGNING_PRIVATE_KEY secret is not set.');
  }
  return found;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
  const [first, second] = process.argv.slice(2);
  try {
    if (first === '--check') {
      const found = problems(second, root);
      if (found.length) throw new Error(`${found.join('\n')}\nSee RELEASING.md.`);
      console.log(`Ready to build ${second}.`);
    } else {
      release(first, root);
      console.log(
        `Committed and tagged v${first}. Nothing was pushed. When ready:\n` +
          `  git push origin HEAD v${first}`,
      );
    }
  } catch (e) {
    console.error(e.message);
    process.exit(1);
  }
}
