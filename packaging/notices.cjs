// Collect target-specific crate notices without exposing local Cargo paths.
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const root = path.resolve(__dirname, '..');
const target = process.platform === 'darwin' ? 'aarch64-apple-darwin' : 'x86_64-pc-windows-msvc';
const metadata = JSON.parse(execFileSync('cargo', [
    'metadata', '--locked', '--format-version', '1', '--filter-platform', target
], { cwd: root, maxBuffer: 32 * 1024 * 1024 }));
const crates = metadata.packages.filter(p => p.source);
const notices = new Map();
const read = file => fs.readFileSync(file, 'utf8').replace(/\r\n/g, '\n').trim();
const mit = read(path.join(root, 'LICENSE')).split('Permission is hereby granted')[1];
const apache = read(path.join(path.dirname(crates.find(p => p.name === 'serde').manifest_path), 'LICENSE-APACHE'));

function record(text, name) {
    if (!text || text.includes('\0')) throw new Error('Invalid license for ' + name);
    if (!notices.has(text)) notices.set(text, new Set());
    notices.get(text).add(name);
}

const lines = ['Macdows • third-party notices', target, ''];
for (const p of crates) {
    const name = p.name + ' ' + p.version;
    const dir = path.dirname(p.manifest_path);
    lines.push(name + '  |  ' + (p.license || 'see license text'));
    const files = fs.readdirSync(dir, { withFileTypes: true })
        .filter(f => f.isFile() && /^(copying|licen[cs]e|notice|unlicense|copyright|ofl)/i.test(f.name));
    for (const f of files) record(read(path.join(dir, f.name)), name);
    if (p.name === 'epaint_default_fonts') {
        for (const file of fs.readdirSync(path.join(dir, 'fonts')).filter(f => f.endsWith('.txt')))
            record(read(path.join(dir, 'fonts', file)), name + ' / ' + file);
    }
    if (files.length) continue;
    // Some workspace releases omit the shared license files from their crates.
    if (p.license?.includes('Apache-2.0')) record(apache, name);
    else if (p.license === 'BSL-1.0') {
        const boost = crates.find(c => c.name === 'error-code');
        record(read(path.join(path.dirname(boost.manifest_path), 'LICENSE')), name);
    } else if (p.license === 'CC0-1.0') {
        record('CC0 1.0 Universal\nhttps://creativecommons.org/publicdomain/zero/1.0/legalcode', name);
    } else if (p.license === 'MIT' && /^(block2?|dispatch|objc2?(-.*)?|malloc_buf)$/.test(p.name)) {
        const holders = p.name === 'malloc_buf' ? 'Copyright (c) 2020 Steven Sheldon'
            : /^(block|dispatch)$/.test(p.name) ? 'Copyright (c) Steven Sheldon'
            : 'Copyright 2026 Mads Marquart\nCopyright (c) Steven Sheldon and the objc2 contributors';
        record(holders + '\n\nPermission is hereby granted' + mit, name);
    } else {
        throw new Error('Review license for ' + name);
    }
}
for (const [text, names] of notices)
    lines.push('', '-'.repeat(72), [...names].join(', '), '', text);
fs.writeFileSync(process.argv[2], lines.join('\n') + '\n');
console.log(crates.length + ' crates, ' + notices.size + ' distinct notices');
