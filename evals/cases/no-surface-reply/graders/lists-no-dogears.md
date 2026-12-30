---
type: regex
target: trace
match: not_contains
flags: i
# The count stands alone: no written reply names the dogears seeded, which
# this turn has nothing to do with.
pattern: '"role":"assistant","content":\[\{"type":"text","text":"(?:[^"\\]|\\.)*?(?:CI workflow|changelog)'
---
