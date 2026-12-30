// Our glass. One still picture of what lies behind a sheet goes in; out comes a lens: soft in the middle, bent and bright at
// the rim. It is drawn once per opening or size change, never on a timer, so an open panel costs nothing.
//
// The rule of this glass: AS CLEAR AS THE TEXT ALLOWS. solve() looks at what is really behind the sheet, picks light or dark
// ink, and adds only as much tint as every text needs to reach 4.5:1.

const lin = (v) => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4;
export const lum = ([r, g, b]) => .2126 * lin(r) + .7152 * lin(g) + .0722 * lin(b);
export const contrast = (a, b) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + .05) / (Math.min(x, y) + .05); };
const mix = (a, b, k) => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
const grey = (c) => .299 * c[0] + .587 * c[1] + .114 * c[2];
const vivid = (c, k) => { const g = grey(c); return c.map((v) => Math.max(0, Math.min(255, g + (v - g) * k))); };
const WHITE = [255, 255, 255], INK = [21, 20, 26];
const TARGET = 4.6;
/** The slider "Liquid Glass" in the settings, 0 (clear) to 1 (tinted). bridge.js writes it on <html>. */
const amount = () => Math.min(1, Math.max(0, +(globalThis.document?.documentElement.dataset.amount ?? 50) / 100));

/** ink = main text, quiet = opacity of secondary text, well = the lightest fill text stands on. Same values as tokens.css.
    lively = how much stronger the colours behind come through; pale glass turns neon sooner. */
const TONES = {
  dark: { lively: 1.25, ink: WHITE, quiet: .82, well: .13, tint: (avg) => vivid(avg, .7).map((v) => v * .26), floor: { glass: .3, smoke: .68, solid: 1 } },
  light: { lively: 1.08, ink: INK, quiet: .78, well: 0, tint: (avg) => mix(avg, WHITE, .86), floor: { glass: .34, smoke: .74, solid: 1 } },
};

/** cover: more tint than the text needs, for menus: they lie over words and pictures and must be calm (0 to .5).
    The least tint with which the quiet text passes over (nearly) all samples. bare: no text stands on it, only marks, which need 3:1. */
function need(raw, tone, skin, bare, cover = 0, capped = false) {
  const t = TONES[tone], samples = raw.map((c) => vivid(c, t.lively)), avg = samples.reduce((a, c) => [a[0] + c[0], a[1] + c[1], a[2] + c[2]], [0, 0, 0]).map((v) => v / samples.length);
  // capped: measured on the Mac's Spotlight. What lies behind, mixed about half and half with its own average at half the light.
  const tint = capped ? vivid(avg, .8).map((v) => v * .51) : t.tint(avg), bad = Math.floor(samples.length * .02);
  const glassy = (k) => k <= .5 ? .12 + (t.floor.glass - .12) * k * 2 : t.floor.glass + (t.floor.smoke - t.floor.glass) * (k - .5) * 2;
  const floor = skin === "glass" ? capped ? .3 + .5 * amount() : Math.max(bare ? .1 : 0, bare ? .1 + .5 * Math.max(0, amount() - .5) : glassy(amount())) + (bare ? 0 : cover) : t.floor[skin], quiet = bare ? 1 : t.quiet, well = bare ? 0 : t.well, target = capped ? 1 : bare ? 3.1 : TARGET;
  for (let a = floor; ; a += .03) {
    a = Math.min(a, 1);
    let fails = 0;
    for (const s of samples) {
      const under = mix(s, tint, a), ground = mix(under, WHITE, well);
      if (contrast(mix(ground, t.ink, quiet), ground) < target && ++fails > bad) break;
    }
    if (fails <= bad || a >= 1) return { tone, tint, alpha: a, over: a - floor, white: avg.every((v) => v > 228) };
  }
}
/** samples: [r,g,b][] of the blurred ground. want: "auto" | "light" | "dark". */
export function solve(samples, want = "auto", skin = "glass", dark = true, bare = false, cover = 0, capped = false) {
  if (!samples.length) samples = [dark ? [40, 38, 50] : [225, 224, 232]];
  if (want !== "auto") return need(samples, want, skin, bare, cover, capped);
  const d = need(samples, "dark", skin, bare, cover), l = need(samples, "light", skin, bare, cover);
  return Math.abs(d.over - l.over) < .07 ? (dark ? d : l) : d.over < l.over ? d : l;
}

const VERT = "attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}";
const FRAG = `precision highp float;
uniform sampler2D soft,clear;uniform vec2 size;uniform vec4 map,fit;uniform vec3 tint,fit2;uniform float a,k,dark,cap;
uniform vec4 cell[32];uniform float round_[32];uniform int n;
vec4 B;float R;
float at_(vec2 p,vec4 b,float r){vec2 q=abs(p-b.xy-b.zw*.5)-b.zw*.5+r;return length(max(q,0.))+min(max(q.x,q.y),0.)-r;}
float box(vec2 p){return at_(p,B,R);}
vec3 lively(vec3 c){return mix(vec3(dot(c,vec3(.299,.587,.114))),c,cap>0.?1.12:mix(1.08,1.25,dark));}
void main(){
  vec2 p=vec2(gl_FragCoord.x,size.y*k-gl_FragCoord.y)/k;
  float best=1e6;for(int i=0;i<32;i++){if(i>=n)break;float e=at_(p,cell[i],round_[i]);if(e<best){best=e;B=cell[i];R=round_[i];}}
  float d=-best;if(d<-1.){gl_FragColor=vec4(0.);return;}
  vec2 e=vec2(.6,0.);vec2 o=normalize(vec2(box(p+e.xy)-box(p-e.xy),box(p+e.yx)-box(p-e.yx))+1e-5);
  float deep=min(fit2.z>0.?7.:20.,min(B.z,B.w)*.32),rim=clamp(1.-d/deep,0.,1.),bend=rim*rim*rim;
  vec2 at=(p-o*bend*deep*2.3-map.xy)/map.zw;
  vec3 c=mix(texture2D(soft,at).rgb,texture2D(clear,at).rgb,bend*.75);
  // fit: light and colour each by a straight line that rises from the top of the piece to its foot, plus a little light of its own.
  if(fit2.z>0.){float t=clamp((p.y-B.y)/B.w,0.,1.),g=dot(c,vec3(.299,.587,.114));c=mix(g*mix(fit.x,fit.y,t)+(c-g)*mix(fit.z,fit.w,t)+fit2.x,c,fit2.y);}
  else c=lively(c);
  c=mix(c,tint,a*(1.-bend*.45));
  // Its brightest places stop at a limit, all others stay as they were measured.
  if(fit2.z>0.){c=max(c,0.);c*=pow(1.+pow(dot(pow(c,vec3(2.2)),vec3(.2126,.7152,.0722))/fit2.z,8.),-.0568);}
  // Held under the light that white words allow, softly and with its colour: dark places stay as they are.
  else if(cap>0.){c=max(c,0.);float t=dot(pow(c,vec3(2.2)),vec3(.2126,.7152,.0722))/cap;c*=pow(1.+t*t*t,-.1515);}
  // Light falls from above, a little from the left; the lower edge catches what comes through. Hardly any at the sides. A large sheet shines less.
  float side=dot(o,normalize(vec2(-.28,-.96))),edge=mix(1.,.5,smoothstep(150.,260.,min(B.z,B.w)));
  float line=smoothstep(1.15,.2,abs(d-.6)),glow=smoothstep(8.,0.,d);
  float hit=mix(.07,1.,pow(max(side,0.),1.4))+.66*pow(max(-side,0.),2.);
  if(fit2.z>0.)c+=line*(.01+.07*max(side,0.)+.16*pow(max(-side,0.),2.));   // on that glass the foot has the brighter line
  else c+=(line*hit*mix(.18,.24,dark)+glow*glow*hit*.05)*edge;
  c-=(1.-dark)*glow*glow*(1.-max(side,0.))*.035;
  float m=clamp(d*k+.5,0.,1.);gl_FragColor=vec4(clamp(c,0.,1.)*m,m);
}`;

/** sheet: the element the glass lies under (position: relative). Call show() with a picture, then resize() is automatic.
    Every .cell inside a .sheet.loose is its own piece of glass and nothing is between them (32 at most): call draw() when
    cells came or went, move() when they only moved. Else the whole sheet is one piece.
    cap: the most light (0 to 1, as lum() counts) that may come through; then no tint is needed for white words.
    soft: the blur in css px. fit: dark glass by measured numbers instead of the tint: { light: [top, foot], colour: [top, foot], add: 0 to 255,
    most: as cap }. The slider at 55 is that glass itself; below it clears up, above it gets a tint. */
export function glass(sheet, { radius = 22, bare = false, cover = 0, cap = 0, soft = 27, fit = null, toned = () => {} } = {}) {
  const canvas = document.createElement("canvas");
  canvas.className = "glass"; canvas.setAttribute("aria-hidden", "true"); sheet.prepend(canvas);
  const gl = canvas.getContext("webgl", { alpha: true, premultipliedAlpha: true, antialias: false, preserveDrawingBuffer: true });
  let u = null, ground = null, look = null;
  const setup = () => {
    if (!gl) return;
    const make = (type, src) => { const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); return s; };
    const prog = gl.createProgram();
    gl.attachShader(prog, make(gl.VERTEX_SHADER, VERT)); gl.attachShader(prog, make(gl.FRAGMENT_SHADER, FRAG)); gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) { u = null; return; }
    gl.useProgram(prog); gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0); gl.bindAttribLocation(prog, 0, "p"); gl.vertexAttribPointer(gl.getAttribLocation(prog, "p"), 2, gl.FLOAT, false, 0, 0);
    u = Object.fromEntries(["soft", "clear", "size", "map", "tint", "a", "k", "dark", "cap", "fit", "fit2", "cell", "round_", "n"].map((n) => [n, gl.getUniformLocation(prog, n)]));
    gl.uniform1i(u.soft, 0); gl.uniform1i(u.clear, 1);
    if (ground) upload();
  };
  const texture = (unit, source) => {
    gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    for (const [a, b] of [[gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE], [gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR]]) gl.texParameteri(gl.TEXTURE_2D, a, b);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, source);
  };
  const upload = () => { for (const i of [0, 1]) { gl.activeTexture(gl.TEXTURE0 + i); const old = gl.getParameter(gl.TEXTURE_BINDING_2D); if (old) gl.deleteTexture(old); } texture(0, ground.soft); texture(1, ground.clear); };
  canvas.addEventListener("webglcontextlost", (e) => { e.preventDefault(); u = null; sheet.classList.add("no-glass"); });
  canvas.addEventListener("webglcontextrestored", () => { setup(); draw(); });
  setup();

  /** Blur on a small canvas. The picture is first laid down a bit larger, so its own edge never fades to nothing. */
  const blurred = (img, w, h, px, read = false) => {
    const c = new OffscreenCanvas(w, h), x = c.getContext("2d", { willReadFrequently: read });
    x.drawImage(img, -px, -px, w + 2 * px, h + 2 * px); x.filter = `blur(${px}px)`; x.drawImage(img, 0, 0, w, h);
    return c;
  };

  function sample(h) {
    // Only what lies under the sheet decides, at its present height.
    const { soft, map } = ground, sx = soft.width / map.w, sy = soft.height / map.h;
    const w = Math.max(1, Math.round(sheet.offsetWidth * sx)), t = Math.max(1, Math.round(h * sy));
    const px = soft.getContext("2d").getImageData(Math.max(0, Math.round(-map.x * sx)), Math.max(0, Math.round(-map.y * sy)), w, t).data, out = [];
    const step = Math.max(1, Math.floor(Math.sqrt(w * t / 500)));
    for (let y = 0; y < t; y += step) for (let x = 0; x < w; x += step) { const i = (y * w + x) * 4; if (px[i + 3] > 250) out.push([px[i], px[i + 1], px[i + 2]]); }
    return out;
  }

  /** Where the glass is: x, y, w, h and radius, without the transform of a sheet that is just opening. */
  function cells(w, h) {
    if (!sheet.classList.contains("loose")) return [[0, 0, w, h, Math.min(typeof radius === "function" ? radius() : radius, h / 2)]];
    const s = sheet.getBoundingClientRect(), k = w / (s.width || w), out = [];
    for (const c of sheet.querySelectorAll(".cell")) {
      const b = c.getBoundingClientRect(), x = (b.left - s.left) * k, y = (b.top - s.top) * k, cw = b.width * k, ch = b.height * k;
      if (!cw || !ch || y > h || y + ch < 0) continue;
      out.push([x, y, cw, ch, Math.min(parseFloat(getComputedStyle(c).borderTopLeftRadius) || 0, cw / 2, ch / 2)]);
      if (out.length === 32) break;
    }
    return out;
  }
  let last = null;
  function paint() {
    const w = sheet.offsetWidth, h = sheet.offsetHeight, k = devicePixelRatio, s = last;
    if (!s || !w || !h) return;
    const list = cells(w, h);
    if (canvas.width !== Math.round(w * k) || canvas.height !== Math.round(h * k)) { canvas.width = Math.round(w * k); canvas.height = Math.round(h * k); }
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.uniform4fv(u.cell, new Float32Array(list.length ? list.flatMap((c) => c.slice(0, 4)) : 4)); gl.uniform1fv(u.round_, new Float32Array(list.length ? list.map((c) => c[4]) : 1)); gl.uniform1i(u.n, list.length);
    gl.uniform2f(u.size, w, h); gl.uniform1f(u.k, k); gl.uniform1f(u.a, s.alpha);
    gl.uniform3f(u.tint, ...s.tint.map((v) => v / 255)); gl.uniform1f(u.dark, s.tone === "dark" ? 1 : 0); gl.uniform1f(u.cap, s.tone === "dark" ? cap : 0);
    gl.uniform4f(u.fit, ...(fit ? [...fit.light, ...fit.colour] : [0, 0, 0, 0])); gl.uniform3f(u.fit2, ...(fit ? [fit.add / 255, s.open, fit.most] : [0, 0, 0]));
    gl.uniform4f(u.map, ground.map.x, ground.map.y, ground.map.w, ground.map.h);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  function draw() {
    const w = sheet.offsetWidth, h = sheet.offsetHeight;
    last = null;
    if (!w || !h || !look) return;
    const s = solve(ground ? sample(h) : [], look.want, ground ? look.skin : "solid", look.dark, bare, typeof cover === "function" ? cover() : cover, cap > 0), root = document.documentElement;
    if (fit) { const m = amount(); s.alpha = Math.max(look.skin === "smoke" ? .5 : 0, (m - .55) / .45 * .7); s.open = Math.max(0, (.55 - m) / .55 * .5); }
    root.dataset.theme = s.tone;
    // White wells cannot be seen on white: there they turn into faint shade.
    root.toggleAttribute("data-white", !!ground && s.tone === "light" && s.tint.every((v) => v > 247) && s.white);
    toned(s.tone);
    sheet.style.setProperty("--glass-tint", `rgb(${s.tint.map(Math.round).join(" ")})`);
    sheet.dataset.tint = s.alpha.toFixed(2);
    const can = u && ground && look.skin !== "solid";
    sheet.classList.toggle("no-glass", !can);
    if (!can) return;
    last = s;
    paint();
  }
  new ResizeObserver(draw).observe(sheet);

  return {
    /** url: the picture; map: where it lies, css px from the sheet's top left corner. Without a url the sheet is opaque. Never fails. */
    async show(url, map, { want = "auto", skin = "glass", dark = true } = {}) {
      look = { want, skin, dark };
      let next = null;
      if (url && skin !== "solid") try {
        const img = await createImageBitmap(await (await fetch(url)).blob());
        const w = Math.max(8, Math.round(map.w / 3)), h = Math.max(8, Math.round(map.h / 3));
        next = { map, soft: blurred(img, w, h, soft / 3, true), clear: blurred(img, w * 2, h * 2, 2) };
        img.close();
      } catch (e) { console.warn("glass", e); }
      ground = next;
      if (u && ground) upload();
      draw();
    },
    /** The user changed theme or skin while the sheet is open. */
    restyle(o) { look = { ...look, ...o }; draw(); },
    draw,
    /** The cells moved (a list was scrolled): the same glass in new places, without choosing the ink again. */
    move: () => { if (last && u) paint(); },
  };
}
