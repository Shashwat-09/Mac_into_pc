// The Trash as a picture, for when the icon pack has none: a glass pail, with paper in it when something is in there.
const draw = (full) => "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128"><defs>
<linearGradient id="a"><stop stop-color="#fff" stop-opacity=".78"/><stop offset=".5" stop-color="#e8ecf2" stop-opacity=".6"/><stop offset="1" stop-color="#fff" stop-opacity=".84"/></linearGradient>
<linearGradient id="b" x2="0" y2="1"><stop stop-color="#7d8796" stop-opacity=".7"/><stop offset="1" stop-color="#d5dbe4" stop-opacity=".7"/></linearGradient></defs>
<ellipse cx="64" cy="117" rx="34" ry="4" fill="#000" opacity=".2"/><ellipse cx="64" cy="22" rx="42" ry="9" fill="url(#b)"/>
${full ? '<path d="M32 24l12-15 17 7 13-9 11 10 12 7-9 9H41z" fill="#fff"/><path d="M44 9l7 14M74 7l-5 17M85 17l-9 8" stroke="#c3cad5" stroke-width="1.500" fill="none"/>' : ""}
<path d="M22 22c0 5 19 9 42 9s42-4 42-9l-9 86c-1 6-15 10-33 10s-32-4-33-10z" fill="url(#a)"/>
<path d="M36 36l6 74M50 38l3 77M64 39v77M78 38l-3 77M92 36l-6 74" stroke="#8792a3" stroke-opacity=".34" stroke-width="2" stroke-linecap="round"/>
<ellipse cx="64" cy="22" rx="42" ry="9" fill="none" stroke="#fff" stroke-width="3"/><ellipse cx="64" cy="22" rx="43.500" ry="10.500" fill="none" stroke="#8a94a4" stroke-opacity=".5"/></svg>`);
const made = {};
export const binPicture = (full) => made[full] ??= draw(full);
