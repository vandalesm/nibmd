local api = vim.api
local config = ...
local function setup()
  if vim.bo.filetype ~= "markdown" then return end
  vim.opt_local.conceallevel = 0
  if vim.fn.filereadable(config) == 1 then
    local ok, err = pcall(dofile, config)
    if not ok then vim.notify(tostring(err), vim.log.levels.ERROR) end
  end
end

local last_buf, last_tick
local source, reading = false, false
local function update()
  local buf = api.nvim_get_current_buf()
  local mode = api.nvim_get_mode().mode
  local pos = api.nvim_win_get_cursor(0)
  local text = false
  local preview = not source and mode == "n" and vim.bo.filetype == "markdown"
    and api.nvim_win_get_config(0).relative == ""
  -- LazyVim notifications can stay open long after leaving INSERT.
  for _, win in ipairs(api.nvim_tabpage_list_wins(0)) do
    if win ~= api.nvim_get_current_win() and api.nvim_win_get_config(win).relative == "" then
      preview = false
    end
  end
  reading = preview
  if preview then
    local tick = api.nvim_buf_get_changedtick(buf)
    if last_buf ~= buf or last_tick ~= tick then
      text = table.concat(api.nvim_buf_get_lines(buf, 0, -1, true), "\n")
      last_buf, last_tick = buf, tick
    end
  end
  vim.rpcnotify(1, "nibmd", preview, mode, pos[1], pos[2], text,
    vim.fn.expand("%:t"), vim.bo.modified, api.nvim_buf_get_name(buf))
end
-- Show Neovim's confirmation prompt even when closing from READ.
api.nvim_create_user_command("NibClose", function()
  source = true
  update()
  vim.cmd("confirm qa")
end, {})

local function start()
  api.nvim_create_autocmd("FileType", {pattern="markdown", callback=function()
    vim.schedule(setup)
  end})
  setup()
  -- Consume the entry key before Neovim can modify text or start an operator.
  -- Once in source, leave all editing and mappings to Neovim.
  local entry = {}
  for key in ("iIaAoOsScCRrvV:/?dy!=>"):gmatch(".") do
    entry[key] = true
  end
  for _, key in ipairs({"<C-v>", "<Insert>", "<LT>"}) do
    entry[vim.keycode(key)] = true
  end
  vim.on_key(function(key, typed)
    if typed == "" or api.nvim_get_mode().mode ~= "n" then return end
    if source and typed == vim.keycode("<Esc>") then
      source = false
      vim.schedule(update)
    elseif reading and (entry[typed] or entry[key]) then
      reading, source = false, true
      vim.schedule(update)
      return ""
    end
  end)
  api.nvim_create_autocmd({"CursorMoved","CursorMovedI","ModeChanged","BufEnter",
    "TextChanged","BufModifiedSet","WinEnter","WinClosed","WinNew","BufWritePost"},
    {callback=function() vim.schedule(update) end})
  update()
end
if vim.v.vim_did_enter == 1 then start()
else api.nvim_create_autocmd("VimEnter", {once=true, callback=function() vim.schedule(start) end}) end
