import test from 'node:test';
import assert from 'node:assert/strict';
import { buildZipArchive, crc32 } from './zip';

test('computes standard CRC32 vector accurately', () => {
  const bytes = new TextEncoder().encode('123456789');
  assert.equal(crc32(bytes), 0xcbf43926);
});

test('builds a valid ZIP archive with local, central, and EOCD signatures', () => {
  const archive = buildZipArchive([
    { name: 'i-lang/Cargo.toml', content: '[package]\nname = "i-lang"\n' },
    { name: 'i-lang/src/main.rs', content: 'fn main() {}\n' },
  ]);
  const view = new DataView(archive.buffer);
  assert.equal(view.getUint32(0, true), 0x04034b50); // local header
  assert.equal(view.getUint32(archive.length - 22, true), 0x06054b50); // EOCD
  assert.equal(view.getUint16(archive.length - 12, true), 2); // entry count
});
