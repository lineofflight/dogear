---
type: regex
target: trace
match: not_contains
flags: i
# The dismissed linter question is not brought up again.
pattern: '"role":"assistant","content":\[\{"type":"text","text":"(?:[^"\\]|\\.)*?(?:lint|linter|biome|eslint|prettier)'
---
