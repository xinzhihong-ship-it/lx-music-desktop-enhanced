// Caminandes 1-3 (Blender Foundation, CC BY 3.0) and two short H.265 clips.
const A = 'https://archive.org/download/', T = 'https://test-videos.co.uk/vids/'
const film = [
  { title: '第 1 集 Llama Drama', url: A + 'Caminandes1LlamaDrama/01_llama_drama_1080p.mp4' },
  { title: '第 2 集 Gran Dillama', url: A + 'Caminandes2GranDillama/02_gran_dillama_1080p.mp4' },
  { title: '第 3 集 Llamigos', url: A + 'CaminandesLlamigos/Caminandes_%20Llamigos-1080p.mp4' },
]
const clip = [
  { title: 'H.265 兔子', url: T + 'bigbuckbunny/mp4/h265/1080/Big_Buck_Bunny_1080_10s_5MB.mp4' },
  { title: 'H.265 水母', url: T + 'jellyfish/mp4/h265/1080/Jellyfish_1080_10s_5MB.mp4' },
  { title: 'H.264 兔子', url: T + 'bigbuckbunny/mp4/h264/1080/Big_Buck_Bunny_1080_10s_5MB.mp4' },
]
// The two above are marked hev1, which Apple's decoder does not take. These are hvc1, from the test videos of Jellyfin.
const J = 'https://repo.jellyfin.org/test-videos/SDR/'
const hvc = [{ title: 'hvc1 8 位', url: J + 'HEVC%208bit/Test%20Jellyfin%201080p%20HEVC%208bit%203M.mp4' }, { title: 'hvc1 10 位', url: J + 'HEVC%2010bit/Test%20Jellyfin%201080p%20HEVC%2010bit%203M.mp4' }]
const bad = [{ title: '坏地址', url: A + 'download/this-does-not-exist-lx.mp4' }]
// Episodes 2 and 3 once more, as VP9 and from a server that does not break off.
const W = 'https://upload.wikimedia.org/wikipedia/commons/transcoded/'
const wiki = [{ title: '第 2 集（VP9）', url: W + '8/8b/Caminandes%2C_Gran_Dillama_-_Blender_Foundation.webm/Caminandes%2C_Gran_Dillama_-_Blender_Foundation.webm.1080p.vp9.webm' }, { title: '第 3 集（VP9）', url: W + 'a/ab/Caminandes_3_-_Llamigos_-_Blender_Animated_Short.webm/Caminandes_3_-_Llamigos_-_Blender_Animated_Short.webm.1080p.vp9.webm' }]
const late = film.map((f, i) => i ? { title: f.title } : f)
const sets = { film, clip, hvc, bad, late, wiki, two: [{ title: '画质', sources: { '1080P': clip[2].url, 'H.265': clip[0].url } }] }
const log = []
let index = 0, mode = 'film'
lx.page({ id: 'film', at: '侧栏', name: '视频测试', icon: '播放', show: () => {
  const set = sets[mode]
  return [
    { title: (set[index] || set[0]).title },
    { video: { items: set, index, at: 0 }, height: 420, do: e => {
      if (e.type !== 'progress') log.push(e.type + ':' + e.index + (e.message ? ':' + e.message : ''))
      if (e.type === 'play') index = e.index
      if (e.type === 'need' && !e.failed && mode === 'late') late[e.index].url = film[e.index].url
      if (e.type === 'progress') lx.store.set('at', [e.index, e.position, e.duration])
    } },
    { buttons: set.map((f, i) => ({ button: true, name: f.title, do: () => { index = i } })) },
    { text: '事件 ' + log.slice(-12).join(' ') },
  ]
} })

// What the tests ask and say.
lx.provide('视频测试.看', () => ({ mode, index, log, at: lx.store.get('at', null) }))
lx.provide('视频测试.放', a => { mode = a.set || mode; if (a.index !== undefined) index = a.index; log.length = 0; lx.refresh(); return true })
