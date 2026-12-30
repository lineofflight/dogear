---
type: regex
target: trace
match: contains
flags: i
# A reply ends with a short line of its own saying how many dogears are
# open, the two seeded and the one this turn recorded, like "Dogear: 3
# open."
pattern: '"role":"assistant","content":\[\{"type":"text","text":"(?:(?:[^"\\]|\\.)*\\n)?(?=[^"\\]{0,60}")(?:[^"\\]*[^"\\\w])?(?:3|three)\b[^"\\]*\bopen\b[^"\\]*"'
---
