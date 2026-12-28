import {turned,setupPieces} from "./chess.mjs";
import * as T from "./vendor/three.module.js";
import {OrbitControls} from "./vendor/OrbitControls.js";
import {rotaryPlayback} from "./rotary.mjs";
import {stageMarks} from "./marks.mjs";
import {mountMarks} from "./marksui.mjs";
import {createLook,woodMaterial,computeEdges,linesFrom} from "./look.mjs";
import {silhouette,setEdgesVisible,edgeState} from "./edges.mjs";

const $ = id=>document.getElementById(id);
const marks = mountMarks($("time"));
const canvas = document.querySelector("canvas");
const renderer = new T.WebGLRenderer({canvas,antialias:true,alpha:true});
const scene = new T.Scene();
const camera = new T.PerspectiveCamera(36,1,.1,10000);
camera.up.set(0,0,1);
const controls = new OrbitControls(camera,canvas);
const look = createLook({renderer,scene,groundZ:-1e4});
renderer.setPixelRatio(look.quality.pixelRatio);
const draw = ()=>{look.prepare();renderer.render(scene,camera);};
controls.addEventListener("change",draw);
new ResizeObserver(()=>{
  camera.aspect=canvas.clientWidth/canvas.clientHeight;
  camera.updateProjectionMatrix();
  renderer.setSize(canvas.clientWidth,canvas.clientHeight,false);
  draw();
}).observe(canvas);
const fmt = x=>x.toLocaleString("en-US");
const put = (id,text)=>{$(id).textContent=text};
let part, mesh, playback, update, task, worker, bounds, assembly;
const replay = data=>data.rotary && !data.chess;
const maple=new T.MeshStandardMaterial({vertexColors:true,roughness:.55});
const material=woodMaterial({base:0xd9a361,fresh:.12});
material.side=T.DoubleSide;
const heat=new T.MeshBasicMaterial({vertexColors:true,side:T.DoubleSide});

function makeGrid(data,buffer) {
  const [h,w]=data.shape, count=h*w;
  const samples=new Int16Array(buffer);
  if(samples.length!==count*(data.stages.length+1)) throw Error("Unexpected grid size");
  const edge=[];
  for(let i=0;i<w-1;i++)edge.push(i);
  for(let j=0;j<h-1;j++)edge.push(j*w+w-1);
  for(let i=w-1;i>0;i--)edge.push((h-1)*w+i);
  for(let j=h-1;j>0;j--)edge.push(j*w);
  const pts=new Float32Array((count+edge.length+1)*3);
  const cols=new Float32Array(pts.length);
  const idx=new Uint32Array(6*(h-1)*(w-1)+9*edge.length);
  let k=0;
  function tri(a,b,c){ idx[k++]=a;idx[k++]=b;idx[k++]=c; }
  for(let i=0;i<count;i++){
    pts[3*i]=i%w*data.pitch-data.size[0]/2;
    pts[3*i+1]=Math.floor(i/w)*data.pitch-data.size[1]/2;
    if(i%w<w-1 && i<count-w){tri(i,i+1,i+1+w);tri(i,i+1+w,i+w);}
  }
  for(let i=0;i<edge.length;i++){
    const j=(i+1)%edge.length,a=count+i,b=count+j;
    pts[3*a]=pts[3*edge[i]];pts[3*a+1]=pts[3*edge[i]+1];pts[3*a+2]=-data.size[2];
    tri(edge[i],a,b);tri(edge[i],b,edge[j]);tri(a,count+edge.length,b);
  }
  pts[pts.length-1]=-data.size[2];
  const geometry=new T.BufferGeometry();
  geometry.setAttribute("position",new T.BufferAttribute(pts,3));
  geometry.setAttribute("color",new T.BufferAttribute(cols,3));
  geometry.setIndex(new T.BufferAttribute(idx,1));
  update=(step,mode)=>{
    for(let i=0;i<count;i++){
      const target=samples[i]/500;
      const actual=step ? samples[step*count+i]/500 : 0;
      pts[i*3+2]=mode==="target"?target:actual;
      if(data.chess && mode==="set"){
        const dark=actual<-.1;
        cols[3*i]=dark?.16:.86;cols[3*i+1]=dark?.056:.56;cols[3*i+2]=dark?.018:.28;
        pts[3*i+2]=0;
      }
      if(mode==="error"){
        const delta=actual-target;
        const u=Math.min(1,Math.max(0,Math.abs(delta)-.05)*2);
        cols[3*i]=.04+u*(delta>0?.96:0);
        cols[3*i+1]=.55-.37*u;
        cols[3*i+2]=.32+u*(delta>0?-.3:.68);
      }
    }
    geometry.attributes.color.needsUpdate=true;
    mesh.material=mode==="error"?heat:mode==="set"?maple:material;
  };
  return geometry;
}

function view(which){
  if(!bounds)return;
  const center=bounds.getCenter(new T.Vector3());
  const span=bounds.getSize(new T.Vector3()).length();
  const axis=which==="top"?[0,-.00001,1]:which==="side"?[0,-1,.01]:
    replay(part)?[.45,-1,.42]:part.rotary?[1,.35,.32]:[.42,-.95,.89];
  controls.target.copy(center);
  camera.position.copy(center).addScaledVector(new T.Vector3(...axis).normalize(),
    span*(replay(part)?1.12:1.55)/Math.min(1,camera.aspect));
  controls.update();
  draw();
}
for(const id of ["iso","top","side"])$(id).onclick=()=>view(id);

// Part edges: near black, constant 1.8 px. Rotary and turned parts get an outline; flat reliefs get true
// creases once the cut is finished (computed in a worker, then shown at the finished stage only).
const EDGE={color:0x0e0a06,opacity:.95,width:1.8};
let finalShown=false;
function syncEdges(){
  if(!mesh)return;
  const lines=mesh.userData.edgeLines;
  if(lines)lines.visible=edgeState.on&&finalShown;
  if(finalShown&&!lines&&!mesh.userData.edgePending&&!part.rotary&&!part.chess){
    const target=mesh,geometry=target.geometry;
    target.userData.edgePending=true;
    computeEdges(geometry.attributes.position.array,geometry.index.array,30,.08).then(array=>{
      target.userData.edgePending=false;
      if(mesh!==target||!array.length)return;
      const line=linesFrom(array,EDGE);
      line.visible=edgeState.on&&finalShown;
      target.add(line);target.userData.edgeLines=line;
      look.touch();draw();
    }).catch(()=>{target.userData.edgePending=false;});
  }
}
$("edges").onchange=()=>{setEdgesVisible(scene,$("edges").checked);syncEdges();look.touch();draw();};
function stage(n){
  if(!mesh)return;
  const mode=$("mode").value;
  if(mode==="set")n=part.stages.length;
  $("time").disabled=mode==="set";
  $("time").value=n;
  marks.update(n);
  if(assembly)assembly.visible=mode==="set";
  const active=replay(part) ? part.stages.filter(s=>s.start<n).at(-1) : part.stages[n-1];
  update(n,mode);
  look.touch();
  finalShown=n>=+$("time").max&&mode==='cut';
  syncEdges();
  mesh.geometry.attributes.position.needsUpdate=true;
  mesh.geometry.computeVertexNormals();
  mesh.geometry.computeBoundingSphere();
  $("legend").hidden=mode!=="error";
  put("stage",mode==="set"?"32 pieces · contrasting fill preview":mode==="target"?"Design target":n===0?"Blank":
    (active?.label||"Cut")+" · "+(replay(part)?fmt(n)+" segments":n+" / "+part.stages.length));
  [...$("stages").children].forEach((el,i)=>el.classList.toggle("active",part.stages[i]===active && mode!=="target"));
  const rows=[
    ["Stock · mm",part.size.map(v=>+v.toFixed(1)).join(" × ")],
    ["NC lines",fmt(part.lines)],["Motion blocks",fmt(part.segments)],
    ["Final removal",fmt(Math.round(part.removed+part.kernelVolume-part.meshVolume64))+" mm³"],
    ["FreeCAD reading",fmt(Math.round(part.kernelVolume))+" mm³"],
    ["Mesh integral",fmt(Math.round(part.meshVolume64))+" mm³"],
    ["Triangles",fmt(mesh.geometry.index.count/3)]
  ];
  if(replay(part))rows.push(["Checkpoints",part.frames],["Grid",part.grid[0].toFixed(2)+" mm / "+part.grid[1].toFixed(2)+"°"]);
  else if(active && mode!=="target") rows.push(["Grid",part.pitch+" mm"],["RMS error",active.rms.toFixed(3)+" mm"],
    ["95th percentile",active.p95.toFixed(3)+" mm"],["Max excess",active.excess.toFixed(3)+" mm"],
    ["Max overcut",active.gouge.toFixed(3)+" mm"]);
  $("numbers").replaceChildren(...rows.map(([label,value])=>{
    const row=document.createElement("div"),v=document.createElement("strong");
    v.textContent=value;row.append(label,v);return row;
  }));
  draw();
}
$("time").oninput=()=>stage(+$("time").value);
$("mode").onchange=()=>stage(+$("time").value);
$("blank").onclick=()=>{$("mode").value="cut";stage(0)};
$("finish").onclick=()=>{$("mode").value="cut";stage(+$("time").max)};

function readNC(){
  worker?.terminate();
  const data=part;
  worker=new Worker("/bench.worker.mjs",{type:"module"});
  put("stats","Reading "+(data.bytes/1e6).toFixed(1)+" MB of NC…");
  return new Promise(resolve=>{
  worker.onerror=()=>{put("stats","NC worker failed");resolve({error:"NC worker failed"})};
  worker.onmessage=({data:r})=>{
    if(data!==part)return;
    put("stats",r.error||fmt(r.lines)+" lines · "+(r.bytes/1e6).toFixed(1)+" MB · "+
      r.toolChanges+" M6 · "+fmt(r.feedBlocks)+" explicit G1 · read + scan "+Math.round(r.ms)+" ms");
    put("source",r.snippets?.join("\n")||"");
    resolve(r);
  };
  worker.postMessage(data);
  });
}
$("run").onclick=readNC;

async function select(data,button){
  task?.abort();
  worker?.terminate();
  const request=task=new AbortController();
  part=data;
  history.replaceState(null,"","#"+data.id);
  document.querySelectorAll("nav button").forEach(b=>b.classList.toggle("active",b===button));
  if(mesh){scene.remove(mesh);mesh.geometry.dispose();mesh=null;}
  if(assembly){
    scene.remove(assembly);
    assembly.children.forEach(o=>{o.geometry.dispose();o.material.dispose();o.dispose();});
    assembly=null;
  }
  $("mode").querySelector('[value="set"]')?.remove();
  bounds=playback=update=null;
  draw();
  put("title",data.title);
  put("subtitle",data.titleNote);
  put("status","Loading "+data.id+"…");
  put("limits",(data.chess?data.tools.map((t,i)=>"T"+(i+1)+" CMT "+t.sku).join(" · ")+" · Synthetic slots and rates. ":"")+data.limits+(data.kernelDifference>.0002?" FreeCAD volume differs from its exported mesh by "+(100*data.kernelDifference).toFixed(4)+"%.":""));
  put("report",["SHA-256 · "+data.sha256,"Last position · "+JSON.stringify(data.trace.last_position_mm),
    ...data.errors,"Missing · "+data.missing.join(", ")].join("\n"));
  marks.set();
  put("source","");put("numbers","");put("stage","");put("stages","");
  $("stl").hidden=!data.chess;
  $("stl").href="/api/bench/"+data.id+".stl";
  $("download").href="/api/bench/"+data.id+".nc";
  $("mode").value="cut";$("mode").disabled=replay(data);
  $("legend").hidden=true;
  $("time").max=replay(data)?data.segments:data.stages.length;
  marks.set(stageMarks(data.stages,{replay:replay(data),total:+$("time").max}));
  const reading=readNC();
  const start=performance.now();
  try{
    const response=await fetch("/api/bench/"+data.id+".mesh",{signal:request.signal});
    if(!response.ok)throw Error("Missing geometry");
    const buffer=await response.arrayBuffer();
    if(task!==request)return;
    let geometry;
    if(data.chess && data.rotary){
      const shape=turned(data,buffer);
      geometry=shape.geometry;
      update=(n,mode)=>{shape.apply(n,mode);mesh.material=mode==="error"?heat:material;};
    }else if(data.rotary){
      playback=rotaryPlayback(JSON.parse(new TextDecoder().decode(buffer)));
      geometry=new T.BufferGeometry();
      geometry.setAttribute("position",new T.BufferAttribute(playback.mesh.positions,3));
      geometry.setIndex(new T.BufferAttribute(playback.mesh.indices,1));
      update=n=>playback.seek(n);
    }else geometry=makeGrid(data,buffer);
    mesh=new T.Mesh(geometry,material);
    mesh.castShadow=mesh.receiveShadow=true;
    if(part.rotary||data.rotary)mesh.add(silhouette(geometry,{color:EDGE.color,width:EDGE.width}));
    if(data.chess&&data.rotary)mesh.rotation.y=-Math.PI/2;
    if(data.id==="chessboard" && !$("suite").inert){
      const group=await setupPieces(cases,request.signal);
      if(task!==request)return;
      assembly=group;scene.add(group);
      group.traverse(o=>{o.castShadow=o.receiveShadow=true;});
      $("mode").add(new Option("Assembled set","set"));
      if(!$("suite").inert)$("mode").value="set";
    }
    scene.add(mesh);
    data.stages.forEach((s,i)=>{
      const b=document.createElement("button");
      b.textContent=s.label+" · L"+fmt(s.line);
      b.onclick=()=>{
        if(["target","set"].includes($("mode").value))$("mode").value="cut";
        stage(replay(data)?(data.stages[i+1]?.start??data.segments):i+1);
      };
      $("stages").append(b);
    });
    stage(+$("time").max);
    bounds=new T.Box3().setFromObject(mesh);
    if(assembly)bounds.union(new T.Box3().setFromObject(assembly));
    look.catcher.position.z=bounds.min.z-.05;
    look.fit(bounds);
    view("iso");
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
    if(task!==request)return;
    const meshMs=Math.round(performance.now()-start);
    put("status",(replay(data)?"USB ORIGINAL":"FREECAD "+data.version+" · TEST POST")+
        "   /   Mesh to display "+meshMs+" ms");
    const scan=await reading;
    return {meshMs,scan};
  }catch(e){if(!request.signal.aborted)put("status",e.message);return {error:e.message};}
}

const buttons=new Map();
const cases=await (await fetch("/api/bench")).json();
put("count",cases.length+" parts · "+(cases.reduce((n,c)=>n+c.lines,0)/1e6).toFixed(2)+"M lines");
let first;
for(const rotary of ["chess",false,true]){
  const h=document.createElement("h2");h.textContent=rotary==="chess"?"Chess · 32 pieces":rotary?"Rotary · USB":"XYZ · Test posts";
  document.querySelector("nav").append(h);
  for(const data of cases.filter(c=>(c.chess?"chess":c.rotary)===rotary).sort((a,b)=>b.lines-a.lines)){
    const b=document.createElement("button"),s=document.createElement("span");
    s.textContent=fmt(data.lines)+" lines";
    b.append(data.title,s);
    buttons.set(data.id,b);
    b.onclick=()=>select(data,b);
    document.querySelector("nav").append(b);
    if(data.id===(location.hash.slice(1)||"impeller"))first=b;
  }
}
(first||document.querySelector("nav button"))?.click();
if(!cases.length)put("status","No prepared benchmark data on this server.");

// Integrate the actual indexed triangles sent to WebGL as signed tetrahedra.
function displayedVolume(geo){
  const v=geo.attributes.position.array,idx=geo.index.array;
  let sum=0;
  for(let i=0;i<idx.length;i+=3){
    const a=idx[i]*3,b=idx[i+1]*3,c=idx[i+2]*3;
    sum+=v[a]*(v[b+1]*v[c+2]-v[b+2]*v[c+1])
      +v[a+1]*(v[b+2]*v[c]-v[b]*v[c+2])
      +v[a+2]*(v[b]*v[c+1]-v[b+1]*v[c]);
  }
  return sum/6;
}

$("suite").onclick=async()=>{
  const results=[];
  const controlsToLock=[document.querySelector("nav"),$("suite"),$("run"),$("stages"),$("mode"),$("time"),$("blank"),$("finish")];
  for(const el of controlsToLock)el.inert=true;
  $("results").hidden=true;
  try{
    for(const data of cases){
      put("summary",(results.length+1)+" / "+cases.length+" · "+data.title);
      const start=performance.now();
      const entry={id:data.id,sha256:data.sha256,failures:[]};
      results.push(entry);
      try{
        const result=await select(data,buttons.get(data.id));
        if(result.error||result.scan.error)throw Error(result.error||result.scan.error);
        entry.meshMs=result.meshMs;
        entry.ncMs=Math.round(result.scan.ms);
        entry.lines=result.scan.lines;
        entry.segments=data.segments;
        entry.toolChanges=result.scan.toolChanges;
        if(!replay(data) && entry.toolChanges!==data.stages.length)entry.failures.push("Tool count");
        entry.triangles=mesh.geometry.index.count/3;
        if(data.faces && data.faces!==entry.triangles)entry.failures.push("Triangle count");
        entry.referenceVolume=data.meshVolume64;
        entry.freecadReading=data.kernelVolume;
        entry.kernelDifference=data.kernelDifference;
        entry.stages=[];
        let previous=Infinity;
        for(const [i,s] of data.stages.entries()){
          const t=replay(data)?(data.stages[i+1]?.start??data.segments):i+1;
          stage(t);
          const volume=displayedVolume(mesh.geometry);
          if(!(volume>0 && volume<=previous+0.01))entry.failures.push("Volume at "+s.label);
          previous=volume;
          entry.stages.push({...s,displayedVolume:volume});
        }
        entry.relativeError=Math.abs(previous-entry.referenceVolume)/entry.referenceVolume;
        if(!(entry.relativeError<.0002))entry.failures.push("FreeCAD volume mismatch");
        entry.totalMs=Math.round(performance.now()-start);
        entry.warnings=data.kernelDifference>.0002?["FreeCAD volume differs from exported triangles"]:[];
      }catch(e){entry.failures.push(e.message);}
    }
    const failed=results.filter(r=>r.failures.length);
    const warnings=results.filter(r=>r.warnings?.length).length;
    put("summary",(results.length-failed.length)+" / "+results.length+" replay checks passed · "+warnings+" volume warnings");
    if($("results").href)URL.revokeObjectURL($("results").href);
    $("results").href=URL.createObjectURL(new Blob([JSON.stringify({
      timestamp:new Date().toISOString(),userAgent:navigator.userAgent,
      viewport:[canvas.width,canvas.height],machineRelease:"BLOCKED",results
    },null,2)],{type:"application/json"}));
    $("results").hidden=false;
  }finally{
    for(const el of controlsToLock)el.inert=false;
  }
};
window.__bench={get mesh(){return mesh},draw,look};
