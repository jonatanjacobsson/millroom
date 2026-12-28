// Stream the actual posted bytes. Keep large files off the render thread.
self.onmessage = async ({data}) => {
  try {
    const start = performance.now();
    const response = await fetch("/api/bench/"+data.id+".nc");
    if (!response.ok) throw Error("NC unavailable");
    const reader = response.body.getReader(), decoder = new TextDecoder();
    let pending="",bytes=0,lines=0,toolChanges=0,feedBlocks=0;
    const snippets=[];
    const wanted = new Set(data.stages.flatMap(s=>[s.line,s.line+1,s.line+2]));
    function inspect(line) {
      lines++;
      if (wanted.has(lines)) snippets.push(lines+"  "+line);
      if (/\bM0?6\b/.test(line)) toolChanges++;
      if (/\bG0?1\b/.test(line)) feedBlocks++;
    }
    for (;;) {
      const {value,done} = await reader.read();
      if (done) break;
      bytes+=value.length;
      const parts = (pending+decoder.decode(value,{stream:true})).split("\n");
      pending=parts.pop();
      for (const line of parts) inspect(line);
    }
    pending += decoder.decode();
    if (pending) inspect(pending);
    if(bytes!==data.bytes || lines!==data.lines) throw Error("Byte or line count changed");
    self.postMessage({ms:performance.now()-start,lines,bytes,toolChanges,feedBlocks,snippets});
  } catch(e) { self.postMessage({error:e.message}); }
};
