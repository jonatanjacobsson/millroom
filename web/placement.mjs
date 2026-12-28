// Nominal bed placement only. Do not use this transform for machine commands.
export const bed = {width:48*25.4, depth:32*25.4, cx:765.75, cy:440, z:28}
export function placement(stock,moves,radius){
 const x=(stock[0]+stock[3])/2, y=(stock[1]+stock[4])/2
 const beyond=([a,b])=>Math.abs(a-x)+radius>bed.width/2+1e-7||Math.abs(b-y)+radius>bed.depth/2+1e-7
 return {origin:[bed.cx-x,bed.cy-y,bed.z-stock[2]],
   outside:moves.find(m=>beyond(m.from)||beyond(m.to))?.line,
   oversized:stock[3]-stock[0]>bed.width||stock[4]-stock[1]>bed.depth}
}
export function pointAt(moves,t){
 const index=Math.max(0,Math.min(moves.length-1,Math.floor(t)))
 const m=moves[index],u=Math.max(0,Math.min(1,t-index))
 return {index,point:m.from.map((v,k)=>v+u*(m.to[k]-v))}
}
