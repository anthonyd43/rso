// Fails when source code names a call that docs/architecture.md section 8 bans.
// Usage: node scripts/check-safety.mjs [root]   (root defaults to the repo)
import { readdir, readFile } from "node:fs/promises";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const BANNED = [
  { rule: "1: never touch the game process", names: ["OpenProcess", "ReadProcessMemory", "WriteProcessMemory", "CreateRemoteThread", "CreateRemoteThreadEx", "VirtualAllocEx", "NtReadVirtualMemory", "NtWriteVirtualMemory"] },
  { rule: "2: never hook", names: ["SetWindowsHookEx", "SetWindowsHookExA", "SetWindowsHookExW", "SetWinEventHook"] },
  { rule: "3: never send input", names: ["SendInput", "keybd_event", "mouse_event"] },
  { rule: "4: devices are non-exclusive and read-only", names: ["DISCL_EXCLUSIVE", "CreateEffect", "SendForceFeedbackCommand", "SendDeviceData"] },
];

// DirectInput methods whose names are ordinary words elsewhere (the Escape key,
// CSS setProperty). Banned only as a method call in Rust.
const BANNED_RUST_METHODS = { rule: "4: devices are non-exclusive and read-only", names: ["SetProperty", "Escape"] };

const SCANNED_DIRS = ["crates", "ui"];
const SCANNED_EXTENSIONS = [".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs"];
const SKIPPED_DIRS = new Set(["target", "node_modules", "dist", "gen", "icons"]);

async function* sourceFiles(dir) {
  let entries;
  try {
    entries = await readdir(dir, { withFileTypes: true });
  } catch (error) {
    if (error.code === "ENOENT") return;
    throw error;
  }
  for (const entry of entries) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (!SKIPPED_DIRS.has(entry.name)) yield* sourceFiles(path);
    } else if (SCANNED_EXTENSIONS.some((extension) => entry.name.endsWith(extension))) {
      yield path;
    }
  }
}

const repoRoot = resolve(fileURLToPath(import.meta.url), "..", "..");
const root = resolve(process.argv[2] ?? repoRoot);
const patterns = BANNED.flatMap(({ rule, names }) =>
  names.map((name) => ({ rule, name, rustOnly: false, pattern: new RegExp(`(?<![A-Za-z0-9_])${name}(?![A-Za-z0-9_])`) })),
);
for (const name of BANNED_RUST_METHODS.names) {
  patterns.push({ rule: BANNED_RUST_METHODS.rule, name, rustOnly: true, pattern: new RegExp(`\\.\\s*${name}\\s*\\(`) });
}

let fileCount = 0;
const hits = [];
for (const dir of SCANNED_DIRS) {
  for await (const path of sourceFiles(join(root, dir))) {
    fileCount += 1;
    const lines = (await readFile(path, "utf8")).split(/\r?\n/);
    lines.forEach((line, index) => {
      for (const { rule, name, rustOnly, pattern } of patterns) {
        if (rustOnly && !path.endsWith(".rs")) continue;
        if (pattern.test(line)) {
          hits.push(`${relative(root, path)}:${index + 1}  ${name}  (safety rule ${rule})`);
        }
      }
    });
  }
}

if (hits.length > 0) {
  console.error(`Banned calls found in ${root}:`);
  for (const hit of hits) console.error(`  ${hit}`);
  console.error("See docs/architecture.md section 8.");
  process.exit(1);
}
console.log(`Safety check passed: ${fileCount} source files, no banned calls.`);
