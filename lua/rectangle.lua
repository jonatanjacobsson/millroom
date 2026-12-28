-- demo
local function rectangle(x,y,w,h,d,step,z,rpm,f,p)
  local lines={"(OFFLINE DRAFT ONLY - PREINSTALLED TOOL - G54 STOCK TOP)","G21 G90 G17 G54"}
  local function add(fmt,...) lines[#lines+1]=string.format(fmt,...) end
  add("G0 Z%.4f",z)
  add("G0 X%.4f Y%.4f",x,y)
  add("S%d M3",rpm)
  for i=1,math.ceil(d/step-1e-10) do
    add("G1 Z%.4f F%.4f",-math.min(i*step,d),p)
    add("G1 X%.4f Y%.4f F%.4f",x+w,y,f)
    add("G1 X%.4f Y%.4f F%.4f",x+w,y+h,f)
    add("G1 X%.4f Y%.4f F%.4f",x,y+h,f)
    add("G1 X%.4f Y%.4f F%.4f",x,y,f)
  end
  add("G0 Z%.4f",z)
  return table.concat(lines,"\n").."\nM5\nM30\n"
end
local preview=rectangle(10,10,40,25,2,1,5,8000,300,90)
return rectangle, preview
