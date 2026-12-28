// received: is told how many bytes of the answer are here, and of how many. 0 when the server does not say.
export async function api(path, data, signal, received) {
  const response = await fetch(
    "/api/" + path,
    data
      ? { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(data), signal }
      : { signal },
  );
  const body = await (received ? counted(response, received) : response.json()).catch(() => {
    throw Error("Server reply " + response.status + " is not JSON");
  });
  if (!response.ok) throw Error(body.error || "Request failed with " + response.status);
  return body;
}
async function counted(response, received) {
  const all = Number(response.headers.get("Content-Length")) || 0, chunks = [];
  let here = 0;
  received(0, all);
  for (const reader = response.body.getReader(); ; ) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    received((here += value.length), all);
  }
  return JSON.parse(await new Blob(chunks).text());
}
