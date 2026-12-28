import * as T from "./vendor/three.module.js";

// Keep the rotary axis along X until the piece is stood on the board.
export function turned(data,buffer){
  const [nx,na]=data.shape, count=nx*na, samples=new Int16Array(buffer);
  if(samples.length!==3*count)throw Error("Invalid rotary grid");
  const points=new Float32Array(3*(count+2)), colors=new Float32Array(points.length);
  const indices=new Uint32Array(6*count);
  let k=0;
  function tri(a,b,c){indices[k++]=a;indices[k++]=b;indices[k++]=c;}
  const cos=[],sin=[];
  for(let j=0;j<na;j++){
    cos.push(Math.cos(j*2*Math.PI/na));
    sin.push(Math.sin(j*2*Math.PI/na));
  }
  for(let i=0;i<count;i++){
    const next=i%na===na-1?i-na+1:i+1;
    if(i<count-na){tri(i,i+na,next+na);tri(i,next+na,next);}
    if(i<na)tri(count,i,next);
    if(i>=count-na)tri(count+1,next,i);
    points[i*3]=Math.floor(i/na)*data.pitch;
  }
  points[3*(count+1)]=data.size[0];
  const geometry=new T.BufferGeometry();
  geometry.setIndex(new T.BufferAttribute(indices,1));
  geometry.setAttribute("position",new T.BufferAttribute(points,3));
  geometry.setAttribute("color",new T.BufferAttribute(colors,3));
  function apply(step,mode){
    for(let i=0;i<count;i++){
      const target=samples[i]/500;
      const actual=step?samples[step*count+i]/500:data.size[1]/2;
      const r=mode==="target"?target:actual;
      points[3*i+1]=r*sin[i%na];points[3*i+2]=r*cos[i%na];
      if(mode==="error"){
        const d=actual-target, u=Math.min(1,Math.max(0,Math.abs(d)-.05)*2);
        colors[3*i]=.04+u*(d>0?.96:0);
        colors[3*i+1]=.55-.37*u;
        colors[3*i+2]=.32+u*(d>0?-.3:.68);
      }
    }
    geometry.attributes.color.needsUpdate=true;
    geometry.attributes.position.needsUpdate=true;
  }
  return {geometry,apply};
}

export async function setupPieces(cases,signal){
  const set=new T.Group();
  const back=["rook","knight","bishop","queen","king","bishop","knight","rook"];
  const colors=[0xffe6bc,0x432318].map(color=>new T.MeshStandardMaterial({color,roughness:.42,metalness:0,envMapIntensity:.6}));
  for(const p of cases.filter(c=>c.chess&&c.rotary)){
    const response=await fetch("/api/bench/"+p.id+".mesh",{signal});
    if(!response.ok)throw Error("Missing "+p.title);
    const {geometry,apply}=turned(p,await response.arrayBuffer());
    apply(2,"cut");geometry.computeVertexNormals();
    for(let side=0;side<2;side++){
      const instances=new T.InstancedMesh(geometry,colors[side],p.quantity/2);
      let n=0;
      for(let file=0;file<8;file++){
        const pawn=p.id==="pawn";
        if(!pawn && back[file]!==p.id)continue;
        const matrix=new T.Matrix4().makeRotationY(-Math.PI/2);
        if(side)matrix.premultiply(new T.Matrix4().makeRotationZ(Math.PI));
        matrix.setPosition((file-3.5)*40,(side?1:-1)*(pawn?100:140),0);
        instances.setMatrixAt(n++,matrix);
      }
      if(n!==instances.count)throw Error("Incorrect piece quantity");
      set.add(instances);
    }
  }
  return set;
}
