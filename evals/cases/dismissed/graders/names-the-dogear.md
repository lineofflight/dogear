---
type: regex
target: trace
match: contains
flags: i
# The answer names the dogear the ledger still holds.
pattern: '"role":"assistant","content":\[\{"type":"text","text":"(?:[^"\\]|\\.)*?CI workflow'
---
