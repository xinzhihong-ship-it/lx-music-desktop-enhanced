// Installed by the host, never sourced from a plugin. One decoder per live port.
import { SegmentTranscoder } from '@hevcjs/core'
import wasmBinary from '@hevcjs/core/dist/wasm/hevc-decode.wasm'
self.HEVCDecoderModule = () => lxDecoderFactory({ instantiateWasm(imports, accept) {
  accept(new WebAssembly.Instance(new WebAssembly.Module(wasmBinary), imports))
} })
self.onmessage = ({ ports: [port] }) => {
  if (!port) return
  self.onmessage = null
  let codec, busy = false, first = true
  port.onmessage = async ({ data }) => {
    if (busy || !(data instanceof Uint8Array) || data.length > 16 * 1024 * 1024) return
    busy = true
    try {
      if (!codec) {
        if (typeof VideoEncoder !== 'function') throw Error('H.264 encoder unavailable')
        codec = new SegmentTranscoder()
        await codec.init()
        await codec.processInitSegment(data)
        port.postMessage(null)
      } else {
        const segment = await codec.processMediaSegment(data)
        if (!segment) throw Error('No decoded frames')
        const init = first ? codec.initResult.initSegment : null
        port.postMessage({ init, segment, stats: codec.lastPerfStats }, [segment.buffer])
        first = false
      }
    } catch (e) {
      port.postMessage({ error: String(e.message).slice(0, 180) })
      close()
    } finally { busy = false }
  }
}
