import test from 'node:test';
import assert from 'node:assert/strict';
import {segments, project, draw} from '../web/toolpath.mjs';
const a = {line:2, end:{X:1,Y:2,Z:5},rapid:true};
const b = {line:3, end:{X:1,Y:2,Z:-1},rapid:false,feed:45};
const r = {moves:[{end:{Z:5}},a,b,a], status:'BLOCKED'};
test('projection preserves depth, source, status and rapid',()=>{
  assert.equal(segments(r).length,2);
  assert.deepEqual(project(r,'XZ').paths[0].to,[1,-1]);
  assert.deepEqual(project(r,'YZ').paths[0].to,[2,-1]);
  assert.equal(project(r).paths[0].line,3);
  assert.equal(project(r).paths[1].rapid,true);
  assert.equal(project(r).status,'BLOCKED');
  assert.throws(()=>project(r,'AB'));
});
test('unknown coordinates break continuity',()=>{
  assert.deepEqual(segments({moves:[a,{end:{X:4}},b]}),[]);
});
test('canvas marks plunges and projects positive Z up',()=>{
  const calls=[];
  const ctx=new Proxy({}, {get:(_,key)=>(...args)=>calls.push([key,...args])});
  draw(ctx,project(r),{x:10,y:20,scale:2});
  assert.deepEqual(calls.find(c=>c[0]==='arc').slice(1,3),[12,16]);
  draw(ctx,project(r,'XZ'),{x:10,y:20,scale:2});
  assert.deepEqual(calls.find(c=>c[0]==='lineTo'),['lineTo',12,22]);
  assert.deepEqual(calls.at(-1),['restore']);
});

import {bed,placement,pointAt} from '../web/placement.mjs'
test('Journeyman centered stock, nominal travel and cutting radius',()=>{
 const stock=[-40,-30,-12,40,30,0]
 const path=[{from:[0,0,5],to:[606.6,0,0],line:7}]
 const p=placement(stock,path,3)
 assert.deepEqual(p.origin,[bed.cx,bed.cy,40])
 assert.equal(p.outside,undefined)
 assert.equal(placement(stock,path,3.01).outside,7)
 assert.equal(placement([0,0,-1,1220,813,0],[],0).oversized,true)
})
test('concurrent XYZ motion, endpoints and replay',()=>{
 const path=[{from:[0,0,5],to:[100,40,-5]},{from:[100,40,-5],to:[100,40,5]}]
 assert.deepEqual(pointAt(path,.5).point,[50,20,0])
 assert.deepEqual(pointAt(path,2).point,[100,40,5])
 assert.deepEqual(pointAt(path,0).point,[0,0,5])
})
