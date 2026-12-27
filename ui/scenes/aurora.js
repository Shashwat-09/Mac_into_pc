// Curtains of light over snow. By day the same sky just before the sun comes.
const VIEW = `
const vec3 EYE=vec3(0.,1.1,0.);const float HOR=.17;
vec3 ray(vec2 px){vec2 p=vec2(px.x-.5*R.x,px.y-HOR*R.y)/R.y;return normalize(vec3(p*1.05,1.));}
`;
export default {
  scale: .5,
  css: ["linear-gradient(#2c5c9f, #a9cfe2 58%, #f3d9d6 80%, #dfe7f2)", "linear-gradient(#050a1e, #0b3a4a 50%, #2f8f78 72%, #0a1428)"],
  geo: VIEW + `
float land(vec2 p,int n){
  float m=.35+.65*smoothstep(2.,16.,abs(p.x-1.5+2.*gn(p*.09)));
  float a=.5,s=0.,w=1.;vec2 q=p*.075+vec2(11.2,3.4);
  for(int i=0;i<n;i++){float r=1.-abs(gn(q))*1.8;r*=r;s+=a*r*w;w=clamp(r*1.1,0.,1.);q=M*q*2.03+5.;a*=.42;}
  return m*pow(s,1.25)*7.6*smoothstep(10.,36.,p.y)*smoothstep(105.,62.,p.y)+.10*gn(p*.3);
}
void main(){
  vec3 d=ray(gl_FragCoord.xy);
  float t=2.,s=0.;bool hit=false;
  for(int i=0;i<260;i++){vec3 q=EYE+d*t;float g=q.y-land(q.xz,6);if(g<.0008*t){hit=true;break;}s=max(g*.26,.0035*t);t+=s;if(t>240.||q.y>9.)break;}
  if(!hit&&d.y>-.0015){O=vec4(0.,0.,-1.,0.);return;}   // below the horizon there is always ground
  float a=t-s,b=t;for(int i=0;i<6;i++){float m=.5*(a+b);vec3 q=EYE+d*m;if(q.y<land(q.xz,6))b=m;else a=m;}t=b;
  vec3 q=EYE+d*t;float e=.0026*t+.004;
  vec3 n=normalize(vec3(land(q.xz-vec2(e,0),7)-land(q.xz+vec2(e,0),7),2.*e,land(q.xz-vec2(0,e),7)-land(q.xz+vec2(0,e),7)));
  O=vec4(n.x,n.z,t,q.y);
}`,
  light: VIEW + `
vec3 sky(vec3 d){
  float y=max(d.y,0.)/length(d.yz);
  vec3 c=mix(dn(0xffdccb,0x1d4a5c),dn(0xe6cbdc,0x12304e),smoothstep(0.,.13,y));
  c=mix(c,dn(0xa6c8e6,0x0a1a38),smoothstep(.06,.34,y));c=mix(c,dn(0x2c5c9f,0x040918),smoothstep(.26,.66,y));
  float f=fbm(vec2(d.x*1.5/(y+.25)+T*.003,y*13.-T*.001)+3.,5);
  return D>.5?c:mix(c,C(0xffd9d6),smoothstep(.02,.4,f)*smoothstep(.03,.12,y)*(1.-smoothstep(.2,.42,y))*.7);
}
float curtain(vec2 q){
  float t=T*.012;
  q+=1.1*vec2(gn(q*.21+vec2(t,2.)),gn(q*.19+vec2(5.,-t)));
  float r=1.-abs(gn(q*vec2(.30,.42)+vec2(-t*.8,t*.5)))*5.6;
  if(r<=0.)return 0.;
  return pow(r,2.2)*(.35+.65*smoothstep(-.4,.5,gn(q*vec2(3.1,1.4)+vec2(t*6.,0.))))*smoothstep(-.42,.3,gn(q*.16+vec2(20.+t,-t*.6)));
}
vec3 glow(vec3 d,float j){
  float up=d.y+.10;vec3 s=vec3(0.);if(up<.03)return s;
  for(int i=0;i<20;i++){
    float k=(float(i)+j)/20.,v=curtain(d.xz/up*(.85+1.25*k))*smoothstep(0.,.10,k)*exp(-k*2.9);
    s+=v*mix(mix(dn(0x6af0b8,0x2cf09a),dn(0x7fe0f4,0x21b8c8),smoothstep(.1,.45,k)),dn(0xe08af0,0x9a48e8),smoothstep(.35,.95,k));
  }
  return s*(D>.5?.325:.42)*smoothstep(.03,.2,up);
}
void main(){
  vec3 d=ray(gl_FragCoord.xy);vec4 g=texelFetch(G,ivec2(gl_FragCoord.xy),0);
  if(g.z<0.){vec3 c=sky(d),a=glow(d,hash(gl_FragCoord.xy))*(1.-mix(.98,.84,D)*smoothstep(.66,.95,gl_FragCoord.y/R.y));O=vec4(show(c+a*(1.-(1.-D)*.8*c)),1.);return;}
  vec3 q=EYE+d*g.z,n=vec3(g.x,sqrt(max(1.-g.x*g.x-g.y*g.y,0.)),g.y);
  float sun=max(dot(n,normalize(vec3(-.6,.3,.55))),0.),snow=smoothstep(.34,.80,n.y);
  float pulse=.8+.3*gn(vec2(q.x*.08+T*.03,T*.02));
  vec3 alb=mix(dn(0x6a7da4,0x2a3550),dn(0xf2f5fb,0xc4d4ea),snow);
  vec3 c=alb*(D>.5?C(0x2f9f86)*.34*pulse*(.10+.9*max(n.y*.5-n.z*1.1,0.))*mix(.45,1.,smoothstep(3.,26.,g.z))+C(0x22305c)*.24:C(0xffb59a)*sun*1.15+C(0x7fa4d8)*(.38+.42*n.y));
  c=mix(c,sky(vec3(d.x,.05,1.))*mix(1.,.42,D),1.-exp(-g.z*mix(.012,.012,D)));
  O=vec4(show(c),1.);
}`,
  over: `
vec3 over(vec3 c){
  float y=gl_FragCoord.y/R.y;if(D<.5)return c;
  float dim=1.-smoothstep(.12,.5,max(c.g,c.b));
  for(int l=0;l<2;l++){
    float s=l==0?110.:210.;vec2 p=gl_FragCoord.xy/R.y*s+float(l)*31.,i=floor(p);float k=hash(i+3.);
    if(k<(l==0?.975:.955))continue;
    if(texelFetch(G,ivec2(gl_FragCoord.xy/R*vec2(textureSize(G,0))),0).z>=0.)return c;
    vec2 o=fract(p)-.5-.3*hash2(i);float r=R.y/s,b=fract(k*977.);
    c+=mix(vec3(.75,.85,1.),vec3(1.,.9,.8),fract(k*331.))*(l==0?.3+.7*b*b:.28*b)*smoothstep(1.25,.15,length(o)*r/(l==0?1.15:1.))*smoothstep(.2,.55,y)*dim*(.82+.18*sin(T*.6+k*900.));
  }
  return c;
}`,
};
