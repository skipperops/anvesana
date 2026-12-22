/* Anvesana WASM engine loader and raw JSON message ABI glue.
 * Works in browsers, Web Workers (importScripts), and Node (module.exports).
 * The WASM module imports no host filesystem, process, network, or storage APIs.
 */
(function (root, factory) {
  if (typeof module === 'object' && module.exports) module.exports = factory();
  else root.AnvesanaEngine = factory();
})(typeof self !== 'undefined' ? self : this, function () {
  'use strict';

  function encode(msg) { return new TextEncoder().encode(JSON.stringify(msg)); }
  function decode(bytes) { return JSON.parse(new TextDecoder().decode(bytes)); }

  class Engine {
    constructor(instance) {
      this.instance = instance;
      this.exports = instance.exports;
      if (typeof this.exports.anv_dispatch !== 'function') {
        throw new Error('WASM module is missing anv_dispatch export');
      }
    }

    static async instantiate(bytes, imports) {
      // Raw TA module has no imports; reject unknown imports explicitly.
      const result = await WebAssembly.instantiate(bytes, imports || {});
      const instance = result.instance || result;
      return new Engine(instance);
    }

    static async load(url) {
      const res = await fetch(url);
      if (!res.ok) throw new Error(`failed to fetch ${url}: ${res.status}`);
      return Engine.instantiate(await res.arrayBuffer());
    }

    dispatch(msg) {
      const input = encode(msg);
      const len = input.length;
      const ptr = this.exports.anv_alloc(len);
      new Uint8Array(this.exports.memory.buffer, ptr, len).set(input);
      let outLen;
      try {
        outLen = this.exports.anv_dispatch(ptr, len);
      } finally {
        this.exports.anv_free(ptr, len);
      }
      const outPtr = this.exports.anv_output_ptr();
      const bytes = new Uint8Array(this.exports.memory.buffer, outPtr, outLen);
      return decode(bytes);
    }
  }

  return { Engine, encode, decode };
});
