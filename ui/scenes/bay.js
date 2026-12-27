// Hills around still water at dusk. Mist walks between them.
const VIEW = `
const vec3 EYE=vec3(0.,1.25,0.);const float HOR=.44;
vec3 ray(vec2 px){vec2 p=vec2(px.x-.5*R.x,px.y-HOR*R.y)/R.y;return normalize(vec3(p*.92,1.));}
`;
export default {
  scale: .75,
  css: ["linear-gradient(#a8c4d8, #f4d3c0 54%, #b9b7c4 58%, #7f93a8)", "linear-gradient(#0a1530, #6b4f77 54%, #2b2f55 58%, #0b1226)"],
  geo: VIEW + `
float land(vec2 p,int n){
  float mid=2.6+3.2*sin(p.y*.07+.4),wide=2.4+p.y*.23,m=smoothstep(wide*.55,wide*2.1,abs(p.x-mid)+1.6*gn(p*.11));
  vec2 o=(p-vec2(-1.5,30.))*vec2(.2,.32);
  m=max(m,exp(-dot(o,o))*.36)*smoothstep(8.,20.,p.y+.35*abs(p.x));m=max(m-.09,0.)/.91;if(m<.002)return -.3;
  float a=.5,s=0.,w=1.;vec2 q=p*.085+vec2(4.2,1.7);
  for(int i=0;i<n;i++){float r=1.-abs(gn(q))*1.7;r*=r;s+=a*r*w;w=clamp(r*1.3,0.,1.);q=M*q*2.03+9.;a*=.47;}
  return m*(s*4.6+.3)-.32;
}
void main(){
  vec3 d=ray(gl_FragCoord.xy);
  float t=3.,s=0.;bool hit=false;
  for(int i=0;i<200;i++){vec3 q=EYE+d*t;if(q.y<-.05&&d.y<0.)break;float g=q.y-land(q.xz,6);if(g<.0008*t){hit=true;break;}s=max(g*.38,.004*t);t+=s;if(t>110.||q.y>6.)break;}
  if(!hit||(EYE+d*t).y<0.){O=vec4(0.,0.,-1.,0.);return;}
  float a=t-s,b=t;for(int i=0;i<6;i++){float m=.5*(a+b);vec3 q=EYE+d*m;if(q.y<land(q.xz,6))b=m;else a=m;}t=b;
  vec3 q=EYE+d*t;float e=.0014*t+.003;
  vec3 n=normalize(vec3(land(q.xz-vec2(e,0),9)-land(q.xz+vec2(e,0),9),2.*e,land(q.xz-vec2(0,e),9)-land(q.xz+vec2(0,e),9)));
  O=vec4(n.x,n.z,t,q.y);
}`,
  light: VIEW + `
vec3 sky(vec3 d){
  float y=max(d.y,0.)/length(d.yz);
  vec3 c=mix(dn(0xffd9b8,0xd98a78),dn(0xefc6c4,0x7d5784),smoothstep(0.,.10,y));
  c=mix(c,dn(0xb7c6dc,0x2f3a72),smoothstep(.05,.26,y));c=mix(c,dn(0x9cc0de,0x0b1533),smoothstep(.2,.52,y));
  float s=max(dot(d,normalize(vec3(.17,.035,1.))),0.);
  c+=dn(0xffd8a8,0xff9a66)*(pow(s,60.)*.32+pow(s,900.)*.5);
  float f=fbm(vec2(d.x*1.6/(y+.3)+T*.0035,y*11.+T*.0012)+7.,5);
  c=mix(c,c*.6+dn(0xffe9dc,0xc77f8e)*.52,smoothstep(.0,.4,f)*smoothstep(.02,.09,y)*(1.-smoothstep(.16,.36,y))*.75);
  return c;
}
vec3 hill(vec3 d,vec4 g){
  vec3 q=EYE+d*g.z,n=vec3(g.x,sqrt(max(1.-g.x*g.x-g.y*g.y,0.)),g.y);
  vec3 L=normalize(vec3(.55,.34,.62));
  float nl=max(dot(n,L)*.85+.15,0.);
  vec3 c=dn(0x56665f,0x2c3650)*(dn(0xffd2a6,0xff9d80)*nl*(D>.5?.55:1.25)+dn(0x93a8c4,0x3c4a80)*(.45+.35*n.y));
  vec3 far=sky(normalize(vec3(d.x,.02,d.z)))*mix(1.,.86,D);
  vec3 air=mix(dn(0x8fa5bd,0x39436f),far,smoothstep(12.,75.,g.z));
  float m=fbm(vec2(q.x*.16-T*.018,q.z*.10+T*.006),4)+.5*fbm(vec2(q.x*.5-T*.03,q.y*2.4),3);
  float low=exp(-max(q.y-.12-.55*max(m,0.),0.)*2.6)*smoothstep(-.32,.36,m);
  c=mix(c,air,1.-exp(-g.z*.026));
  return mix(c,mix(air,dn(0xffe6d6,0x9a86ac),.62),low*smoothstep(6.,26.,g.z)*.82);
}
void main(){
  vec3 d=ray(gl_FragCoord.xy);vec4 g=texelFetch(G,ivec2(gl_FragCoord.xy),0);
  if(g.z>0.){O=vec4(show(hill(d,g)),1.);return;}
  if(d.y>=0.){O=vec4(show(sky(d)),1.);return;}
  float t=EYE.y/-d.y,k=exp(-t*.05);vec2 w=EYE.xz+d.xz*t;
  vec2 v=vec2(gn(w*vec2(1.1,3.2)+vec2(T*.10,T*.16)),gn(w*vec2(1.7,4.6)+vec2(-T*.12,T*.13)+40.));
  v+=.5*vec2(gn(w*vec2(3.7,9.)+T*.22),gn(w*vec2(4.1,11.)-T*.2+9.))*k;
  float calm=smoothstep(-.3,.45,gn(w*vec2(.12,.3)+vec2(T*.01,3.)));
  vec2 bend=v*vec2(.012,.042)*mix(.25,1.,calm)*(.35+k);
  // The mirrored ray walks over the land as the camera saw it.
  // Three times with more or less wave, so that its edge is torn softly.
  vec3 c=vec3(0.),b=vec3(w.x,0.,w.y),r=d;float part=0.,j=hash(gl_FragCoord.xy)*.22;
  for(int n=0;n<3;n++){
  float k=.08+.24*float(n)+j,s=.35,s0=0.,s1=0.;int top=0;vec4 at=vec4(0.);vec3 to=d;r=normalize(vec3(d.x+bend.x*k,abs(d.y+bend.y*k)+.001,d.z));
  bool hit=false;
  for(int i=0;i<18;i++){
    vec3 e=b+r*s-EYE;vec2 px=e.xy/e.z/.92*R.y+vec2(.5*R.x,HOR*R.y);if(px.y>R.y&&!hit)break;
    vec4 m=texelFetch(G,ivec2(clamp(px,vec2(0.),R-1.)),0);bool in_=m.z>0.&&m.z<length(e);
    if(in_){at=m;to=e;}
    if(hit){if(in_)s1=s;else s0=s;s=.5*(s0+s1);if(i>top+6){c+=hill(normalize(to),at);part+=1.;break;}}
    else if(in_){hit=true;s1=s;s=.5*(s0+s1);top=i;}
    else{s0=s;s*=1.7;if(s>90.||i>10)break;}
  }}
  if(part<3.)c+=sky(r)*(3.-part);
  c/=3.;
  float f=.12+.88*pow(1.-min(-d.y*1.35,1.),3.2);
  c=mix(dn(0x4d7089,0x101c3c),c*.94,f);
  // Mist on the water, far out.
  float a=fbm(vec2(w.x*.12-T*.016,w.y*.07+T*.005)+3.,4);
  c=mix(c,mix(sky(normalize(vec3(d.x,.02,1.))),dn(0xffe6d6,0x9a86ac),.35),smoothstep(-.1,.5,a)*smoothstep(8.,60.,t)*.6);
  O=vec4(show(c),1.);
}`,
};
