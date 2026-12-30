-- Dogear for Rex: an action that opens the open loops in a split beside the
-- focused terminal. Enter pastes the selected loop at that terminal's prompt,
-- without submitting it, and closes the split.
--
-- Keep this file beside Rex's init.lua and load it from there:
--
--   require("dogear")
--   rex.bind("shift+cmd+o", "dogear")

local terminal = "com.superlogical.terminal"

rex.action{
  name        = "dogear",
  title       = "Dogear: Open Loops",
  description = "Pick an open loop and paste it into the focused terminal.",
  keywords    = "loops pick",
  args        = { all = "boolean?" }, -- every workspace's loops
  run         = function(ctx, args)
    local target = ctx.block_id
    if target == nil then error("dogear: no focused terminal", 0) end

    -- Dogear shows the workspace it runs in, so it starts where the program in
    -- the focused terminal is: an agent's worktree, or the shell's directory.
    local running = rex.block.call(terminal, "process", { block_id = target })
    local front = running and (running.foreground or running.child)

    local command = { "dogear", "ui", "--rex-target", target }
    if args.all then table.insert(command, "--all") end

    local _, err = rex.session.new_split{
      anchor_id = target,
      direction = "horizontal", -- side by side
      side      = "after",      -- on the right
      ratio     = 0.6,          -- what the focused terminal keeps
      focus     = true,
      layout    = rex.layout.block{
        flavor  = terminal .. ".shell",
        options = {
          command      = command,
          cwd          = front and front.cwd,
          -- Where Dogear's installer puts it, for a login shell without it.
          path_prepend = { (os.getenv("HOME") or "") .. "/.local/bin" },
        },
      },
    }
    if err ~= nil then error(err, 0) end
  end,
}
