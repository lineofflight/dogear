-- Dogear for Rex: an action that opens the dogears in a floating layer
-- over the window. Enter pastes the selected dogear at that terminal's prompt,
-- without submitting it, and closes the floating layer.
--
-- Keep this file beside Rex's init.lua and load it from there:
--
--   require("dogear")
--   rex.bind("shift+cmd+o", "dogear")

local terminal = "com.superlogical.terminal"

rex.action{
  name        = "dogear",
  title       = "Dogear: Show",
  description = "Pick a dogear and paste it into the focused terminal.",
  keywords    = "dogears pick",
  args        = { all = "boolean?" }, -- every workspace's dogears
  run         = function(ctx, args)
    local target = ctx.block_id
    if target == nil then error("dogear: no focused terminal", 0) end

    -- Dogear shows the workspace it runs in, so it starts where the program in
    -- the focused terminal is: an agent's worktree, or the shell's directory.
    local running = rex.block.call(terminal, "process", { block_id = target })
    local front = running and (running.foreground or running.child)

    local command = { "dogear", "ui", "--rex-target", target }
    if args.all then table.insert(command, "--all") end

    local _, err = rex.session.new_layer{
      bounds = { 0.18, 0.12, 0.64, 0.65 },
      focus  = true,
      layout = rex.layout.block{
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
