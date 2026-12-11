import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
// @ts-expect-error plain JS script without types
import { addRelease, problems, release } from './release.mjs';

const made: string[] = [];
afterEach(() => made.splice(0).forEach((dir) => rmSync(dir, { recursive: true, force: true })));

/** A throwaway repository holding just the files a release touches. */
function repo(pubkey = 'abc', endpoint = 'https://github.com/me/bloop/latest.json') {
  const root = mkdtempSync(join(tmpdir(), 'bloop-release-'));
  made.push(root);
  mkdirSync(join(root, 'desktop', 'src-tauri'), { recursive: true });
  const write = (file: string, text: string) => writeFileSync(join(root, file), text);
  write(
    'desktop/src-tauri/tauri.conf.json',
    JSON.stringify(
      { version: '0.1.0', plugins: { updater: { pubkey, endpoints: [endpoint] } } },
      null,
      2,
    ),
  );
  write(
    'desktop/src-tauri/Cargo.toml',
    '[package]\nname = "bloop-desktop"\nversion = "0.1.0"\n\n[dependencies]\nuuid = { version = "1" }\n',
  );
  write(
    'desktop/src-tauri/Cargo.lock',
    '[[package]]\r\nname = "other"\r\nversion = "0.1.0"\r\n\r\n[[package]]\r\nname = "bloop-desktop"\r\nversion = "0.1.0"\r\n',
  );
  write('CHANGELOG.md', '# Changelog\n\n## Unreleased\n\n- Something new.\n');
  const git = (...args: string[]) =>
    execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trim();
  git('init', '-q');
  git('config', 'user.name', 'test');
  git('config', 'user.email', 'test@example.invalid');
  git('config', 'commit.gpgsign', 'false');
  git('config', 'tag.gpgsign', 'false');
  git('config', 'core.autocrlf', 'false');
  git('add', '.');
  git('commit', '-qm', 'start');
  const read = (file: string) => readFileSync(join(root, file), 'utf8');
  return { root, git, read, write };
}

describe('npm run release', () => {
  it('bumps every version, writes the changelog, commits and tags', { timeout: 60_000 }, () => {
    const { root, git, read, write } = repo();
    release('0.2.0', root, '2026-12-07');

    expect(JSON.parse(read('desktop/src-tauri/tauri.conf.json')).version).toBe('0.2.0');
    expect(read('desktop/src-tauri/Cargo.toml')).toContain('version = "0.2.0"');
    expect(read('desktop/src-tauri/Cargo.toml')).toContain('uuid = { version = "1" }');
    expect(read('desktop/src-tauri/Cargo.lock')).toContain('"bloop-desktop"\r\nversion = "0.2.0"');
    expect(read('desktop/src-tauri/Cargo.lock')).toContain('"other"\r\nversion = "0.1.0"');
    expect(read('CHANGELOG.md')).toBe(
      '# Changelog\n\n## Unreleased\n\n## 0.2.0 - 2026-12-07\n\n- Something new.\n',
    );
    expect(git('tag', '--list')).toBe('v0.2.0');
    expect(git('status', '--porcelain')).toBe('');
    expect(git('log', '-1', '--format=%s')).toBe('Release 0.2.0');

    // With nothing written under Unreleased, the commits since the last release are listed.
    write('notes.txt', 'x');
    git('add', '.');
    git('commit', '-qm', 'Fix the thing');
    release('0.2.1', root, '2026-12-08');
    expect(read('CHANGELOG.md')).toContain('## 0.2.1 - 2026-12-08\n\n- Fix the thing\n\n## 0.2.0');
  });

  it('changes nothing when it refuses', { timeout: 60_000 }, () => {
    const { root, git, write } = repo();
    expect(() => release('v0.2.0', root)).toThrow('Usage');
    expect(() => release(undefined, root)).toThrow('Usage');
    expect(() => release('0.0.9', root)).toThrow('older');
    write('stray.txt', 'x');
    expect(() => release('0.2.0', root)).toThrow('other changes');
    expect(git('tag', '--list')).toBe('');
    expect(git('log', '--format=%s')).toBe('start');
  });

  it('keeps older entries below the new one', () => {
    const log = '# Changelog\r\n\r\n## Unreleased\r\n\r\n- B\r\n\r\n## 1.0.0 - x\r\n\r\n- A\r\n';
    expect(addRelease(log, '1.1.0', 'y')).toBe(
      '# Changelog\n\n## Unreleased\n\n## 1.1.0 - y\n\n- B\n\n## 1.0.0 - x\n\n- A\n',
    );
    expect(() => addRelease('# Changelog\n', '1.0.0', 'y')).toThrow('Unreleased');
  });

  it('stops the workflow while setup is unfinished', { timeout: 60_000 }, () => {
    const ready = { HAS_SIGNING_KEY: 'true' };
    expect(problems('v0.1.0', repo().root, ready)).toEqual([]);
    const bare = repo(
      'REPLACE_WITH_UPDATER_PUBLIC_KEY',
      'https://github.com/OWNER/REPO/latest.json',
    );
    // Wrong tag, no public key, placeholder repository, no signing key.
    expect(problems('v9.9.9', bare.root, { HAS_SIGNING_KEY: 'false' })).toHaveLength(4);
  });
});
