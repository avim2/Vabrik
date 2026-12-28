-- function fake() end
--[[ function fake2()
end ]]
local M = {} -- @@ local M +0
local function helper(a, b) -- @@ function helper +5
  if a then return b end
  for i = 1, 3 do print(i) end
  while a do a = nil end
  repeat a = 1 until a
end
function M.open(path) -- @@ function M::open +2
  return [[ function fake3() ]]
end
function M.sub.deep:close() end -- @@ function M.sub.deep::close +0
M.read = function(self) return "end" end -- @@ function M::read +0
local write = function(x) -- @@ function write +4
  local inner = function() end -- @@ function inner +0
  return inner
  -- end
end
local limit = 10 -- @@ local limit +0
global = 5
local t = { -- @@ local t +3
  run = function() return 1 end, -- @@ function run +0
  ["x"] = 2,
}
return M
