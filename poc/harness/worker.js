/* Killable Web Worker hosting one WASM engine instance and one session. */
'use strict';
if (typeof importScripts === 'function') {
  importScripts('./engine.js');
}

let engine = null;
let ready = null;

async function start(wasmUrl) {
  if (!engine) {
    const { Engine } = typeof AnvesanaEngine !== 'undefined' ? AnvesanaEngine : self.AnvesanaEngine;
    engine = await Engine.load(wasmUrl || './engine.wasm');
    ready = true;
  }
  return engine;
}

self.onmessage = async function (event) {
  const msg = event.data || {};
  if (msg.type === 'boot') {
    try {
      await start(msg.wasmUrl);
      self.postMessage({ type: 'ready', abi: engine.exports.anv_version() });
    } catch (e) {
      self.postMessage({ type: 'fatal', error: String(e && e.message || e) });
    }
    return;
  }
  try {
    await start();
    const response = engine.dispatch(msg);
    self.postMessage({ type: 'response', id: msg.id, response });
    if (response && Array.isArray(response.events)) {
      for (const ev of response.events) self.postMessage({ type: 'event', id: msg.id, event: ev });
    }
  } catch (e) {
    self.postMessage({ type: 'fatal', id: msg.id, error: String(e && e.message || e) });
  }
};
