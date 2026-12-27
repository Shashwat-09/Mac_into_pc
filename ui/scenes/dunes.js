// A sea of sand. The land is worked out once; what moves is the light: the sun of the hour, shadows of clouds, blown sand.
const VIEW = `
const vec3 EYE=vec3(0.,6.2,0.);
vec3 ray(vec2 px){vec2 p=(px-.5*R)/R.y;return normalize(vec3(p.x*.86,(p.y-.17)*.86,1.));}
const vec2 SUN=vec2(-.94,.34);
`;
export default {
  scale: .8,
  css: ["linear-gradient(#a9c3dc, #f3dcc8 40%, #e2a985 62%, #c57f63)", "linear-gradient(#0b1230, #38406f 40%, #232c56 62%, #10142e)"],
  geo: VIEW + `
// One dune from trough (f 0) over the crest (f c) to the next trough. r: how round the crest is; a sharp one on a low dune is a hard line.
float prof(float f,float c,float r){float s=f<c?f/c:(1.-f)/(1.-c),q=sqrt(1.+r*r);s=(q-sqrt((1.-s)*(1.-s)+r*r))/(q-r);float u=s*s*(1.5-.5*s);return f<c?mix(u,s*s*(3.-2.*s),.8):u;}
float land(vec2 p){
  float far=p.y;p.y=80.*log(1.+max(p.y,0.)/80.);
  float w=p.y*.088+p.x*.062+1.25*vn(p*vec2(.052,.04)+vec2(3.,8.))+.22*vn(p*.17+9.),k=floor(w);
  float a=mix(.3,1.,vn(vec2(p.x*.07+k*7.3,p.y*.03+k*3.1))),h=3.4*a*prof(w-k,.7,.04);
  float w2=p.y*.12-p.x*.10+1.9*vn(p*.075+31.),j=floor(w2);
  h+=.7*prof(w2-j,.6,.45)*mix(.1,1.,vn(vec2(p.x*.11+j*5.1,j*9.7)))*(1.-.5*a)*exp(-far*.02);
  return h*(1.+min(far,120.)*.0022);
}
void main(){
  vec3 d=ray(gl_FragCoord.xy);
  float t=2.,s=0.;bool hit=false;
  for(int i=0;i<220;i++){vec3 q=EYE+d*t;float g=q.y-land(q.xz);if(g<.0006*t){hit=true;break;}s=max(g*.42,.004*t);t+=s;if(t>240.||(d.y>0.&&q.y>6.))break;}
  if(!hit){O=vec4(0.,0.,-1.,0.);return;}
  float a=t-s,b=t;for(int i=0;i<7;i++){float m=.5*(a+b);vec3 q=EYE+d*m;if(q.y<land(q.xz))b=m;else a=m;}t=b;
  vec3 q=EYE+d*t;float e=.0016*t+.004;q.xz-=normalize(d.xz)*e*2.2;float h=land(q.xz);   // a step back, or a crest shows its far side
  vec3 n=normalize(vec3(land(q.xz-vec2(e,0))-land(q.xz+vec2(e,0)),2.*e,land(q.xz-vec2(0,e))-land(q.xz+vec2(0,e))));
  // The angle a sun must stand above to reach this grain of sand.
  float up=-1.,l=.05;for(int i=0;i<40;i++){up=max(up,(land(q.xz+SUN*l)-h-.01)/l);l*=1.17;}
  O=vec4(n.x,n.z,t,up);
}`,
  light: VIEW + `
vec3 sky(vec3 d){
  float y=max(d.y,0.)/length(d.yz),day=1.-smoothstep(3.2,6.2,abs(H-12.6));
  vec3 low=D>.5?C(0x474f86):mix(C(0xf7c9a4),C(0xf6e3d2),day),mid=D>.5?C(0x1f2d60):mix(C(0xd9b9c4),C(0xc3d6e6),day),top=D>.5?C(0x070d26):mix(C(0x7f9fc9),C(0x8db7de),day);
  vec3 c=mix(low,mid,smoothstep(0.,.11,y));c=mix(c,top,smoothstep(.04,.36,y));
  float g=max(dot(d,normalize(vec3(SUN.x,.12,SUN.y))),0.);
  c+=(D>.5?C(0x7f8fd0)*.22:C(0xffc890)*.55)*pow(g,7.)*(1.-smoothstep(.0,.3,y));
  float f=fbm(vec2(d.x*2.2/(y+.22)+T*.004,d.y*15.)+vec2(0.,T*.002),4);
  c+=(D>.5?C(0x6a74a8)*.25:C(0xfff0e4)*.32)*smoothstep(.02,.42,f)*smoothstep(.0,.05,y)*(1.-smoothstep(.1,.24,y));
  return c;
}
void main(){
  vec3 d=ray(gl_FragCoord.xy);vec4 g=texelFetch(G,ivec2(gl_FragCoord.xy),0);
  if(g.z<0.){O=vec4(show(sky(d)),1.);return;}
  vec3 q=EYE+d*g.z,n=vec3(g.x,sqrt(max(1.-g.x*g.x-g.y*g.y,0.)),g.y);
  float day=1.-smoothstep(3.2,6.2,abs(H-12.6)),alt=D>.5?.30:mix(.17,.36,day)+.02*sin(T*.021);
  vec3 L=normalize(vec3(SUN.x,alt,SUN.y));
  float lit=smoothstep(-.05,.07,alt-g.w),nl=dot(n,L);
  float drift=fbm(q.xz*.035+vec2(T*.012,-T*.007),3);
  lit*=mix(.55,1.,smoothstep(-.28,.12,drift));
  // Ripples of the wind, only near by.
  float near=exp(-g.z*.035),rp=q.x*3.1+q.z*4.6+2.2*vn(q.xz*.5)+.8*vn(q.xz*1.9);
  nl+=near*.055*sin(rp*4.)*smoothstep(.2,.5,n.y)*vn(q.xz*.33+5.);
  vec3 sun=D>.5?C(0xc4d0ff)*.74:mix(C(0xffb27a)*1.75,C(0xffe2bc)*1.62,day),sand=dn(0xeeb08a,0x8294d0);
  vec3 amb=D>.5?C(0x2a3a80)*.17:mix(C(0x8a6fa8),C(0x9791c4),day)*.62;
  vec3 c=sand*(sun*max(nl*.92+.08,0.)*lit+amb*(.55+.45*n.y)+C(0xffa070)*(D>.5?.02:.14)*(1.-n.y)*(1.-lit*.6));
  // Haze lies in the hollows and fills up with distance; thin sand runs with the wind.
  float veil=fbm(vec2(q.x*.10+q.z*.05-T*.045,q.z*.22+T*.01),4);
  float fog=1.-exp(-g.z*mix(.0095,.0085,D)*(1.+.9*exp(-q.y*.9))-max(veil,0.)*.5*smoothstep(12.,60.,g.z));
  // The land ends somewhere: until there it has turned wholly into the sky behind it, or its end is a hard line.
  float away=smoothstep(100.,225.,g.z);
  vec3 hz=sky(normalize(vec3(d.x,mix(.015,d.y,away),d.z)));
  O=vec4(show(mix(c,hz*mix(1.,mix(.4,1.,smoothstep(30.,190.,g.z)),D),mix(clamp(fog,0.,1.)*.97,1.,away))),1.);
}`,
  over: `
vec3 over(vec3 c){
  if(D<.5)return c;
  vec2 p=gl_FragCoord.xy/R.y*150.,i=floor(p);float k=hash(i+3.);
  if(k>.982){vec2 z=vec2(textureSize(G,0));if(texelFetch(G,ivec2(gl_FragCoord.xy/R*z),0).z<0.){float y=gl_FragCoord.y/R.y;
    vec2 o=fract(p)-.5-.3*hash2(i);float r=R.y/150.;c+=(.25+.6*fract(k*977.))*smoothstep(1.3,.2,length(o)*r)*smoothstep(.72,1.,y)*(.8+.2*sin(T*.5+k*900.));}}
  return c;
}`,
};
