-- Local adapter only. Arguments are numbers validated by Millroom.
local rectangle = dofile("lua/rectangle.lua")
local values = {}
for i=1,10 do values[i]=assert(tonumber(arg[i])) end
io.write(rectangle(table.unpack(values)))
