// The engine of the moving scenes. A scene is a file with up to four parts:
//   geo    GLSL, drawn once per size: the land, as normal, distance and shadow. May be slow, it is done in strips.
//   light  GLSL, drawn for each picture at `scale` of the full size: all colour and movement.
//   over   GLSL, small sharp things on top at full size (stars).
//   css    [day, night]: what is shown where there is no WebGL2.
export const SCENES = [{ id: "dunes", name: "Dunes" }, { id: "bay", name: "Bay" }, { id: "silk", name: "Silk" }, { id: "aurora", name: "Aurora" }];
const FILES = { dunes: () => import("./dunes.js"), bay: () => import("./bay.js"), silk: () => import("./silk.js"), aurora: () => import("./aurora.js") };
const MOST = 1.9e6;   // pixels: on larger screens the picture is enlarged a little. At twice as many it looks the same and costs 40 MB more
const SLOW = .9;      // seconds from still to moving, and back unless pause() is told otherwise

const VERT = `#version 300 es
void main(){gl_Position=vec4(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.,0.,1.);}`;
const HEAD = `#version 300 es
precision highp float;precision highp int;
uniform vec2 R;uniform float T,D,H;uniform highp sampler2D G,S;out vec4 O;
uint mixed(vec2 p){uvec2 q=uvec2(ivec2(p))*uvec2(1597334673u,3812015801u);uint n=(q.x^q.y)*1597334673u;n^=n>>15;n*=2246822519u;return n^(n>>13);}
float hash(vec2 p){return float(mixed(p)>>8)/16777216.;}
vec2 hash2(vec2 p){uint n=mixed(p);return vec2(n&65535u,n>>16)/32768.-1.;}
float vn(vec2 p){vec2 i=floor(p),f=p-i;f=f*f*f*(f*(f*6.-15.)+10.);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+1.),f.x),f.y);}
float gn(vec2 p){vec2 i=floor(p),f=p-i,u=f*f*f*(f*(f*6.-15.)+10.);
return mix(mix(dot(hash2(i),f),dot(hash2(i+vec2(1,0)),f-vec2(1,0)),u.x),mix(dot(hash2(i+vec2(0,1)),f-vec2(0,1)),dot(hash2(i+1.),f-1.),u.x),u.y);}
const mat2 M=mat2(.8,.6,-.6,.8);
float fbm(vec2 p,int n){float a=.5,s=0.;for(int i=0;i<n;i++){s+=a*gn(p);p=M*p*2.02+17.;a*=.5;}return s;}
vec3 C(int c){vec3 v=vec3(c>>16&255,c>>8&255,c&255)/255.;return v*(v*(v*.305306+.682171)+.012523);}
vec3 dn(int day,int night){return D>.5?C(night):C(day);}
vec3 show(vec3 c){c=max(c,0.);c=mix(c,.7+.3*(1.-exp((.7-c)/.3)),step(.7,c));return mix(12.92*c,1.055*pow(c,vec3(1./2.4))-.055,step(.0031308,c));}
`;
// Smooths the steps along a ridge: a mean along the edge, only where there is an edge.
const TIDY = `
void main(){
  vec2 e=1./R,u=gl_FragCoord.xy*e;vec3 o=texture(S,u).rgb,w=vec3(.3,.59,.11);
  float n=dot(texture(S,u+vec2(0.,e.y)).rgb,w),s=dot(texture(S,u-vec2(0.,e.y)).rgb,w),r=dot(texture(S,u+vec2(e.x,0.)).rgb,w),l=dot(texture(S,u-vec2(e.x,0.)).rgb,w);
  vec2 g=vec2(r-l,n-s);float k=length(g);
  if(k>.035){vec2 v=vec2(-g.y,g.x)/k*e;o=mix(o,(texture(S,u+v*.6).rgb+texture(S,u-v*.6).rgb+texture(S,u+v*1.5).rgb+texture(S,u-v*1.5).rgb)*.25,smoothstep(.035,.1,k)*.85);}
  O=vec4(o,1.);
}`;
// The screen: between two key pictures, with grain at full size, so that long gradients have no steps.
const LAST = `
uniform sampler2D A,B;uniform float F;
void main(){
  vec2 u=gl_FragCoord.xy/R;vec3 o=over(mix(texture(A,u).rgb,texture(B,u).rgb,F));
  float n=hash(gl_FragCoord.xy)+hash(gl_FragCoord.yx+371.)-1.;
  O=vec4(o+n*(1.6+2.*(1.-abs(2.*dot(o,vec3(.333))-1.)))/255.,1.);
}`;
// The light is dear and moves slowly. So it is drawn for a key picture every third of a second, one strip of it with each
// picture on the screen, and the screen fades from key to key. That makes it ten times cheaper and nobody can tell.
const KEY = 1 / 3, STRIPS = 8, TIDIES = 2, JOBS = STRIPS + TIDIES;

// Numbers in a shader get coarse when the time grows for days. So the time of a scene runs for four hours, comes slowly to rest,
// and runs the same way back: always fine, and never a jump.
const LONG = 14400, REST = 30, bend = (x) => x < REST ? x * x / (2 * REST) + REST / 2 : x;
const tide = (t) => { const x = ((t + 2 * REST) % (2 * LONG) + 2 * LONG) % (2 * LONG), y = Math.min(x, 2 * LONG - x); return (y > LONG / 2 ? LONG - bend(LONG - y) : bend(y)) - 2 * REST; };

const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function engine(canvas, scene, dark, hour) {
  const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, depth: false, powerPreference: "low-power" });
  if (!gl || gl.isContextLost() || !gl.getExtension("EXT_color_buffer_float")) return null;
  const NAMES = ["R", "T", "D", "H", "F", "G", "S", "A", "B"];
  // Whoever asks how a shader came out waits until it is built, half a second with some. The page has to answer meanwhile, so
  // all are begun first and nobody asks before they are done.
  const side = gl.getExtension("KHR_parallel_shader_compile");
  const begin = (src) => {
    const p = gl.createProgram();
    p.parts = [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, HEAD + src]].map(([type, text]) => { const s = gl.createShader(type); gl.shaderSource(s, text); gl.compileShader(s); gl.attachShader(p, s); return s; });
    gl.linkProgram(p);
    return p;
  };
  const make = async (p) => {
    for (let i = 0; side && i < 1500 && !gl.isContextLost() && !gl.getProgramParameter(p, side.COMPLETION_STATUS_KHR); i++) await wait(i < 100 ? 3 : 15);
    const good = gl.getProgramParameter(p, gl.LINK_STATUS);
    if (!good && !gl.isContextLost()) console.error("scene", p.parts.map((s) => gl.getShaderInfoLog(s)).join(" "), gl.getProgramInfoLog(p));
    p.parts.forEach((s) => gl.deleteShader(s));
    if (!good) return null;
    gl.useProgram(p);
    const at = Object.fromEntries(NAMES.map((n) => [n, gl.getUniformLocation(p, n)]));
    ["G", "S", "A", "B"].forEach((n, i) => gl.uniform1i(at[n], i)); gl.uniform1f(at.D, dark ? 1 : 0);
    return { p, at };
  };
  const begun = [scene.geo, scene.light, TIDY, (scene.over ?? "vec3 over(vec3 c){return c;}") + LAST].map((src) => src && begin(src)), made = [];
  for (const p of begun) made.push(p && await make(p));
  const [geo, light, tidy, last] = made;
  if (!light || !tidy || !last || (scene.geo && !geo)) return null;
  gl.bindVertexArray(gl.createVertexArray());
  const room = (format, w, h, filter) => {
    const t = gl.createTexture(), f = gl.createFramebuffer();
    gl.activeTexture(gl.TEXTURE7); gl.bindTexture(gl.TEXTURE_2D, t); gl.texStorage2D(gl.TEXTURE_2D, 1, format, w, h);
    for (const [k, v] of [[gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE], [gl.TEXTURE_MIN_FILTER, filter], [gl.TEXTURE_MAG_FILTER, filter]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
    gl.bindFramebuffer(gl.FRAMEBUFFER, f); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0);
    return { t, f };
  };
  const drop = (v) => { if (v) for (const r of [v.land, v.raw, ...v.keys]) if (r) { gl.deleteTexture(r.t); gl.deleteFramebuffer(r.f); } };
  /** Draws strip i of n of a pass into `to` (null: the screen). */
  const pass = (prog, v, to, w, h, t, i = 0, n = 1) => {
    gl.bindFramebuffer(gl.FRAMEBUFFER, to?.f ?? null); gl.viewport(0, 0, w, h); gl.useProgram(prog.p);
    [prog === geo ? null : v.land, prog === tidy ? v.raw : null, prog === last ? v.keys[0] : null, prog === last ? v.keys[1] : null].forEach((r, k) => { gl.activeTexture(gl.TEXTURE0 + k); gl.bindTexture(gl.TEXTURE_2D, r?.t ?? null); });
    gl.uniform2f(prog.at.R, w, h); gl.uniform1f(prog.at.T, tide(t)); gl.uniform1f(prog.at.H, hour());
    const y = Math.floor(h * i / n);
    gl.enable(gl.SCISSOR_TEST); gl.scissor(0, y, w, Math.floor(h * (i + 1) / n) - y);
    if (prog === last) gl.uniform1f(prog.at.F, Math.min(1, (t - v.from) / KEY));
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
  const job = (v, key, t, i) => i < STRIPS ? pass(light, v, v.raw, v.w, v.h, t, i, STRIPS) : pass(tidy, v, key, v.w, v.h, t, i - STRIPS, TIDIES);
  /** Until the graphics chip is done. Without these rests the whole desktop would stand still for a moment. */
  const rest = async () => {
    const done = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0); gl.flush();
    for (let i = 0; i < 2000 && done && gl.clientWaitSync(done, 0, 0) === gl.TIMEOUT_EXPIRED; i++) await wait(1);
    gl.deleteSync(done);
  };
  let view = null, turn = 0;
  return {
    /** Prepares for a new size and leaves the old picture up meanwhile. False when it was overtaken or the context died. */
    async size(W, H, t) {
      const mine = ++turn, k = Math.min(1, Math.sqrt(MOST / (W * H)));
      W = Math.max(2, Math.round(W * k)); H = Math.max(2, Math.round(H * k));
      const w = Math.max(2, Math.round(W * scene.scale)), h = Math.max(2, Math.round(H * scene.scale));
      const v = { w, h, from: t, done: 0, land: geo ? room(gl.RGBA16F, w, h, gl.NEAREST) : null, raw: room(gl.RGB10_A2, w, h, gl.LINEAR), keys: [0, 1, 2].map(() => room(gl.RGB10_A2, w, h, gl.LINEAR)) };
      const steps = [], strips = Math.ceil(w * h / 9e4);
      if (geo) for (let i = 0; i < strips; i++) steps.push(() => pass(geo, v, v.land, w, h, 0, i, strips));
      for (const n of [0, 1]) for (let i = 0; i < JOBS; i++) steps.push(() => job(v, v.keys[n], t + n * KEY, i));
      for (const step of steps) { step(); await rest(); if (mine !== turn || gl.isContextLost()) { drop(v); return false; } }
      drop(view); view = v;
      if (canvas.width !== W || canvas.height !== H) { canvas.width = W; canvas.height = H; }
      return true;
    },
    draw(t) {
      const v = view;
      if (!v) return;
      while (t >= v.from + KEY) {
        while (v.done < JOBS) job(v, v.keys[2], v.from + 2 * KEY, v.done++);
        v.keys.push(v.keys.shift()); v.from += KEY; v.done = 0;
      }
      const due = Math.min(JOBS, Math.ceil((t - v.from) / KEY * JOBS));
      while (v.done < due) job(v, v.keys[2], v.from + 2 * KEY, v.done++);
      pass(last, v, null, canvas.width, canvas.height, t);
    },
    /** The picture of second t, all of it now. The land stays. */
    jump(t) {
      const v = view;
      if (!v) return;
      for (const n of [0, 1]) for (let i = 0; i < JOBS; i++) job(v, v.keys[n], t + n * KEY, i);
      v.from = t; v.done = 0; this.draw(t);
    },
    lost: () => gl.isContextLost(),
    free() { turn++; view = null; const x = gl.getExtension("WEBGL_lose_context"); x?.loseContext(); return x; },
  };
}

const parked = new WeakMap();   // canvases whose context was given back by stop()
const NOTHING = { stop() {}, pause() {}, resume() {}, frame: () => null, flat: true };

/** The gradient that stands in for a scene, as a picture. */
function gradient(css, w, h) {
  const c = document.createElement("canvas"), x = c.getContext("2d", { willReadFrequently: true }); c.width = 960; c.height = Math.max(1, Math.round(960 * h / w));
  const a = (parseFloat(/\(([\d.]+)deg/.exec(css)?.[1] ?? 180)) * Math.PI / 180, l = (Math.abs(c.width * Math.sin(a)) + Math.abs(c.height * Math.cos(a))) / 2, dx = Math.sin(a) * l, dy = -Math.cos(a) * l;
  const g = x.createLinearGradient(c.width / 2 - dx, c.height / 2 - dy, c.width / 2 + dx, c.height / 2 + dy), stops = [...css.matchAll(/(#[0-9a-f]{6})(?: ([\d.]+)%)?/g)];
  stops.forEach((m, i) => g.addColorStop(m[2] ? m[2] / 100 : i && 1, m[1]));   // only the first and the last come without a place
  x.fillStyle = g; x.fillRect(0, 0, c.width, c.height);
  return c;
}

/** What stands in for a scene until it is drawn: its colours, for the style sheet and as a picture. */
export async function face(id, dark) {
  const css = (await (FILES[id] ?? FILES.dunes)()).default.css[dark ? 1 : 0];
  return { css, picture: gradient(css, innerWidth, innerHeight) };
}

/** Resolves when the first picture stands.
 *  dark: day or night face, else by the hour. hour: 0 to 24 to begin with, else the clock; it goes on with the clock. at: the second to begin with.
 *  shows: the hour to begin with when the light is elsewhere than the clock; it walks to the clock from there.
 *  still: one picture, the canvas keeps it and no context stays; such a canvas can not be used for a moving scene later.
 *  fresh(): called when a new picture stands after the graphics chip had dropped the old one; in between the parent shows the gradient.
 *  frame(dt): draws now, dt seconds further, and gives the canvas, to copy from in the same task. flat: true when there is no WebGL.
 *  seek(t, hour) goes to that second and hour at once, also while it rests. pause(seconds) slows down for so long. resume(true) runs at full speed at once.
 *  Without WebGL or a living context frame() gives the gradient. */
export async function start(canvas, id, { fps = 30, still = false, dark, hour, shows: first, at, fresh } = {}) {
  const scene = (await (FILES[id] ?? FILES.dunes)()).default;
  const born = Date.now(), clock = () => { if (hour != null) return (hour + (Date.now() - born) / 36e5) % 24; const d = new Date(); return d.getHours() + d.getMinutes() / 60 + d.getSeconds() / 3600; };
  const night = dark ?? (clock() < 6.5 || clock() >= 19);
  const measure = () => { const k = devicePixelRatio; return [Math.round(canvas.clientWidth * k) || canvas.width, Math.round(canvas.clientHeight * k) || canvas.height]; };
  const css = scene.css[night ? 1 : 0], paint = () => { canvas.style.background = css; }, ground = () => gradient(css, ...measure()), flat = () => { let g; return { ...NOTHING, frame: () => g ??= ground() }; };
  if (still) {
    const [w, h] = measure(), c = new OffscreenCanvas(w, h), view = await engine(c, scene, night, clock), x = view && canvas.getContext("2d");
    const ok = !!x && await view.size(w, h, at ?? 40);
    if (ok) { view.draw(at ?? 40); canvas.width = c.width; canvas.height = c.height; x.drawImage(c, 0, 0); } else paint();
    view?.free();
    return ok ? { ...NOTHING, frame: () => canvas, flat: false } : flat();
  }
  if (parked.has(canvas)) {
    const back = new Promise((r) => canvas.addEventListener("webglcontextrestored", r, { once: true }));
    await wait(0); parked.get(canvas).restoreContext(); parked.delete(canvas);
    await Promise.race([back, wait(2000)]);
  }
  // The hour of the picture follows the clock, but after a long rest it walks there: an hour in four seconds, no jump of the light.
  let shows = first ?? clock();
  const age = (dt) => { const far = (clock() - shows + 36) % 24 - 12; shows = (shows + Math.max(-dt / 4, Math.min(dt / 4, far)) + 24) % 24; };
  const make = () => engine(canvas, scene, night, () => shows);
  let view = await make();
  if (!view) { paint(); return flat(); }
  // The same second everywhere: the clock screen begins where the wallpaper is.
  let t = at ?? Date.now() / 1000 % 7200, rate = 0, goal = 1, slow = SLOW, raf = 0, then = 0, dead = false, later = 0;
  const loop = (now) => {
    raf = 0;
    if (dead || !view) return;
    const gap = now - then;
    if (gap >= 1000 / fps - 3) {
      const dt = Math.min(gap, 100) / 1000; then = now;
      rate = goal ? Math.min(1, rate + dt / SLOW) : Math.max(0, rate - dt / slow);
      const step = dt * rate * rate * (3 - 2 * rate); t += step; age(step);
      view.draw(t);
    }
    if (goal || rate) raf = requestAnimationFrame(loop);
  };
  const go = () => { if (!raf && !dead && view) { then = performance.now(); raf = requestAnimationFrame(loop); } };
  // A canvas that lost its context is a white sheet with a broken picture on it, whatever lies behind. So it hides and its parent takes the gradient.
  let bare = false;
  const strip = (on) => { bare = on; canvas.style.visibility = on ? "hidden" : ""; if (canvas.parentElement) canvas.parentElement.style.background = on ? css : ""; };
  const fit = async () => {
    const v = view;
    if (!v || !await v.size(...measure(), t) || v !== view || dead) return;
    v.draw(t);
    if (bare) { strip(false); if (goal) go(); fresh?.(); }
  };
  const lost = (e) => { e.preventDefault(); view = null; if (!dead) strip(true); };
  const back = async () => { if (dead) return; const v = await make(); if (dead) return void v?.free(); view = v; fit(); };
  canvas.addEventListener("webglcontextlost", lost); canvas.addEventListener("webglcontextrestored", back);
  let seen = measure().join();
  const watch = new ResizeObserver(() => { const s = measure().join(); if (s === seen) return; seen = s; clearTimeout(later); later = setTimeout(fit, 150); });
  await fit(); watch.observe(canvas); go();
  return {
    stop() {
      if (dead) return;
      dead = true; watch.disconnect(); clearTimeout(later); cancelAnimationFrame(raf);
      canvas.removeEventListener("webglcontextrestored", back);
      const x = view?.free(); if (x) parked.set(canvas, x);
    },
    pause(seconds = SLOW) { goal = 0; slow = seconds; },
    resume(now) { goal = 1; if (now) rate = 1; go(); },
    seek(to, hour) { t = to; if (hour != null) shows = (hour + 24) % 24; if (!dead && view && !view.lost()) view.jump(t); },
    frame(dt = 0) { if (dead) return null; if (!view || view.lost()) return ground(); age(dt); view.draw(t += dt); return canvas; },
    flat: false,
    get time() { return t; },
    get hour() { return shows; },
  };
}
