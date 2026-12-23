// Offscreen Chromium. No preload, DOM access, or reader credentials.
const {app, BrowserWindow} = require('electron')
const {createInterface} = require('node:readline')
app.disableHardwareAcceleration()
app.commandLine.appendSwitch('force-device-scale-factor', '1')
app.on('login', e => e.preventDefault())
const inbox = 'https://x.com/messages'
let alerts = false
let win
function restrict(e, url) {
  url = e.url || url
  try { if (new URL(url).origin === 'https://x.com') return } catch {}
  e.preventDefault()
}
app.whenReady().then(() => {
  win = new BrowserWindow({show:false, width:900, height:700, backgroundColor:'#282828',
    webPreferences:{offscreen:true, sandbox:true, contextIsolation:true, nodeIntegration:false,
      partition:process.argv.includes('remember-chat') ? 'persist:chat' : 'chat', devTools:false, disableDialogs:true, backgroundThrottling:false}})
  const web = win.webContents
  web.setWindowOpenHandler(() => ({action:'deny'}))
  web.on('will-navigate', restrict)
  web.on('will-redirect', restrict)
  function allowed(sender, permission, url) {
    if (!alerts || sender !== web || permission !== 'notifications') return false
    try { return new URL(url).origin === 'https://x.com' } catch { return false }
  }
  web.session.setPermissionRequestHandler((sender, permission, done, details) => done(allowed(sender, permission, details.requestingUrl)))
  web.session.setPermissionCheckHandler((sender, permission, origin) => allowed(sender, permission, origin))
  web.session.on('will-download', e => e.preventDefault())
  web.on('will-attach-webview', e => e.preventDefault())
  web.on('render-process-gone', () => app.exit(1))
  web.on('did-fail-load', (_, code, desc, url, main) => { if(main && code !== -3) app.exit(1) })
  web.setFrameRate(20)
  let blocked = false, dirty = false
  web.on('paint', (_, damage, image) => {
    if (blocked) { dirty = true; return }
    const {width,height} = image.getSize()
    if (!width || !height || width > 2048 || height > 1440) return
    const pixels = image.toBitmap()
    if (pixels.length !== width*height*4) return
    const header = Buffer.alloc(8)
    header.writeUInt32LE(width); header.writeUInt32LE(height,4)
    process.stdout.write(header)
    if (!process.stdout.write(pixels)) {
      blocked = true
      process.stdout.once('drain', () => { blocked = false; if (dirty) {dirty=false; web.invalidate()} })
    }
  })
  const input = createInterface({input: process.stdin})
  input.on('close', () => app.exit())
  input.on('line', line => {
    const msg = JSON.parse(line)
    switch(msg.type) {
      case 'resize': win.setContentSize(msg.w,msg.h); break
      case 'pause': web.stopPainting(); web.setAudioMuted(true); break
      case 'resume': web.setAudioMuted(false); web.startPainting(); web.invalidate(); break
      case 'alerts': alerts = msg.enabled === true; break
      case 'inbox': web.loadURL(inbox).catch(() => {}); break
      case 'text': web.insertText(msg.text); break
      case 'copy': web.copy(); break
      case 'cut': web.cut(); break
      case 'all': web.selectAll(); break
      case 'mouseDown': web.focus(); web.sendInputEvent(msg); break
      default: web.sendInputEvent(msg)
    }
  })
  web.loadURL(inbox).catch(() => {})
}).catch(() => app.exit(1))
