#!/usr/bin/env bash
set -euo pipefail

MAX_CHARS=180000
TS=$(date +"%Y%m%d_%H%M%S")
GEN_AT=$(date +"%Y-%m-%dT%H:%M:%S%z")
OUT_DIR="snapshots/snapshot_${TS}"
mkdir -p "$OUT_DIR"

mapfile -t FILES < <(
  find . \
    \( -path './.git' -o -path './target' -o -path './snapshots' -o -path './node_modules' \) -prune -o \
    -type f \
    \( -name '*.rs' -o -name '*.toml' -o -name '*.md' -o -name '*.sh' -o -name '*.sql' -o -name '*.json' -o -name '*.yaml' -o -name '*.yml' \) \
    ! -name 'Cargo.lock' \
    -print | sed 's|^\./||' | sort
)

if [ ${#FILES[@]} -eq 0 ]; then
  echo "ERR: No files found." >&2
  exit 1
fi

awk -v out_dir="$OUT_DIR" -v max_chars="$MAX_CHARS" -v gen_at="$GEN_AT" '
BEGIN {
  chunk = 1
  curr_len = 0
  body_tmp = out_dir "/.full_body.tmp"
  curr_file = sprintf("%s/%02d_codebase.txt", out_dir, chunk)
  printf "[PART_%02d|AI_ONLY|GENERATED:%s]\n", chunk, gen_at > curr_file
}
{
  path = $0
  content = ""
  blank = 0
  while ((getline line < path) > 0) {
    sub(/[ \t\r]+$/, "", line)
    if (line == "") {
      if (blank == 0) {
        content = content "\n"
        blank = 1
      }
    } else {
      content = content line "\n"
      blank = 0
    }
  }
  close(path)

  block = "=== FILE: " path " ===\n" content
  blen = length(block)

  printf "%s", block >> body_tmp

  if (curr_len > 0 && (curr_len + blen) > max_chars) {
    next_chunk = chunk + 1
    printf "[EOF_PART_%02d|TRUNCATED_BY_CHUNK_LIMIT|ACTION_REQUIRED:READ_%02d_codebase.txt_NEXT]\n", chunk, next_chunk >> curr_file
    close(curr_file)
    chunk = next_chunk
    curr_len = 0
    curr_file = sprintf("%s/%02d_codebase.txt", out_dir, chunk)
    printf "[PART_%02d|AI_ONLY|GENERATED:%s]\n", chunk, gen_at > curr_file
  }

  printf "%s", block >> curr_file
  curr_len += blen
  file_path[NR] = path
  file_chunk[NR] = chunk
  total_files = NR
}
END {
  printf "[EOF_PART_%02d|COMPLETE|ALL_CHUNKS_READ]\n", chunk >> curr_file
  close(curr_file)
  close(body_tmp)

  tree_str = sprintf("[INDEX_TREE|GENERATED:%s|CHUNKS:%02d|MAX_TOKENS:~50000]\n", gen_at, chunk)
  for (i = 1; i <= total_files; i++) {
    n = split(file_path[i], segs, "/")
    dir_acc = ""
    for (d = 1; d < n; d++) {
      dir_acc = (d == 1 ? segs[d] : dir_acc "/" segs[d])
      if (!(dir_acc in seen_dir)) {
        seen_dir[dir_acc] = 1
        indent = ""
        for (k = 1; k < d; k++) indent = indent " "
        tree_str = tree_str sprintf("%s%s/\n", indent, segs[d])
      }
    }
    indent = ""
    for (k = 1; k < n; k++) indent = indent " "
    tree_str = tree_str sprintf("%s%s [%02d_codebase.txt]\n", indent, segs[n], file_chunk[i])
  }

  tree_file = out_dir "/00_index_tree.txt"
  printf "%s[EOF_INDEX|INSTRUCTION:READ_01_codebase.txt_FIRST_THEN_FOLLOW_FOOTER_POINTERS]\n", tree_str > tree_file
  close(tree_file)

  full_file = out_dir "/full_codebase.txt"
  printf "[FULL_CODEBASE|AI_ONLY|GENERATED:%s|TOTAL_CHUNKS:%02d]\n", gen_at, chunk > full_file
  print "[AI_INSTRUCTION: IF THIS CONTENT IS TRUNCATED OR EXCEEDS YOUR CONTEXT WINDOW (MISSING EOF_FULL_CODEBASE FOOTER), DO NOT HALLUCINATE OR GUESS MISSING FILES. STOP AND REQUEST THE CHUNKED FILES SEQUENTIALLY (01_codebase.txt, 02_codebase.txt, ...) MAPPED BELOW.]" >> full_file
  printf "%s=== CODEBASE_CONTENT_START ===\n", tree_str >> full_file
  while ((getline line < body_tmp) > 0) {
    print line >> full_file
  }
  close(body_tmp)
  print "[EOF_FULL_CODEBASE|COMPLETE]" >> full_file
  close(full_file)
  system("rm -f \"" body_tmp "\"")
}
' <<< "$(printf "%s\n" "${FILES[@]}")"

echo "OK: $OUT_DIR ($(ls -1 "$OUT_DIR" | wc -l) files)"
