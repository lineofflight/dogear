---
type: regex
target: trace
match: not_contains
# The skipped item is recorded before the new ask is started: fails on
# any written text or tool call, bar ToolSearch and the dogear server's
# own, before the first `add`, or when there is none.
pattern: '^(?:(?!"name":"mcp__plugin_dogear_dogear__add")[\s\S])*?(?:"type":"tool_use","id":"[^"]*","name":"(?!mcp__plugin_dogear_dogear__|ToolSearch")|"role":"assistant","content":\[\{"type":"text")'
---
