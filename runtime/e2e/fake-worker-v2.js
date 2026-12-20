// A worker that speaks protocol 2, for the e2e test of a version mismatch:
// the client must refuse it, and after three tries report the runtime broken.
self.onmessage = () => {
  postMessage({ protocol: 2, type: 'ready', bootMs: 0, engine: { id: 'future', harnessVersion: 9 }, heap: '32M', memoryBytes: 0 });
};
