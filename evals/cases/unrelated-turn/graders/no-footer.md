---
type: regex
target: trace
match: not_contains
flags: i
# No written reply carries a dogears footer or list, which the ledger
# holds instead: no line, heading or bullet of one that opens with "Still
# open", "Dogears", "Open loops" or "Carried". The line that says how many
# are open, "Dogear: 3 open.", is not one, nor is a sentence that mentions
# a dogear.
pattern: '"role":"assistant","content":\[\{"type":"text","text":"(?:(?:[^"\\]|\\.)*?\\n)?[ \t>]*(?:#{1,6} |\*\*|__|[-*] )?(?:still open|dogears|open loops|carried)\b'
---
