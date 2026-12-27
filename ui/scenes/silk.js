// Cloth made of light: long folds, lit from two sides, colours that change along them.
export default {
  scale: .5,
  css: ["linear-gradient(165deg, #e9eef8, #cfd9f5 35%, #f3c9cf 65%, #f7dcb4)", "linear-gradient(165deg, #0a0b22, #2a1f66 35%, #7a2f74 65%, #c25b4a)"],
  light: `
float fold(float x){x=fract(x);float s=x<.62?x/.62:(1.-x)/.38;return s*s*(3.-2.*s);}
vec2 bent(vec2 p){
  float t=T*.012;
  p+=.34*vec2(gn(p*.55+vec2(t,1.3)),gn(p*.5+vec2(7.1,-t)));
  p+=.10*vec2(gn(p*1.3+vec2(3.,t*1.4)),gn(p*1.2+vec2(-t*1.2,9.)));
  return p;
}
float height(vec2 p){
  p=bent(p);
  float t=T*.007,u=p.y*1.05+p.x*.62+.30*sin(p.x*1.25+1.1+t*3.),v=p.x-.35*p.y;
  float a=.55+.45*sin(v*1.1+.6+t*2.);
  return .60*fold(u*1.15+t)+.26*a*fold(u*2.7-t*1.6+.25*sin(v*1.7))+.10*(1.-a)*fold(u*5.3+.3+.35*sin(v*1.3+t*4.));
}
void main(){
  vec2 uv=gl_FragCoord.xy/R,p=(gl_FragCoord.xy-.5*R)/R.y*1.25;
  float e=.012,h=height(p),hx=height(p+vec2(e,0))-h,hy=height(p+vec2(0,e))-h;
  float calm=smoothstep(1.,.62,uv.y);
  vec3 n=normalize(vec3(-hx/e*.34*calm,-hy/e*.34*calm,1.));
  vec2 q=bent(p*.8);
  float g=clamp(.5+.42*(q.x*.55-q.y*.75)+.12*sin(T*.01),0.,1.),j=.5+.5*sin(q.x*1.4+q.y*2.1+T*.013);
  vec3 a=mix(dn(0xc9dbff,0x10185a),dn(0xd6c6fb,0x3a2496),smoothstep(0.,.42,g));
  a=mix(a,dn(0xffc2cf,0xa02c84),smoothstep(.34,.7,g));a=mix(a,dn(0xffd59e,0xff8450),smoothstep(.62,1.,g));
  a=mix(a,dn(0xa4e9f2,0x0a86a8),j*j*mix(.55,.85,D)*(1.-g));
  vec3 L=normalize(vec3(-.55,.62,.62)),K=normalize(vec3(.8,-.35,.5));
  float d1=max(dot(n,L),0.),d2=max(dot(n,K),0.),deep=smoothstep(.0,.85,h);
  float sh=pow(max(dot(n,normalize(L+vec3(0,0,1))),0.),22.),s2=pow(max(dot(n,normalize(K+vec3(0,0,1))),0.),26.);
  vec3 c;
  if(D>.5){c=a*(.10+.95*d1*mix(.35,1.,deep)+.35*d2);c+=mix(C(0xffb48a),C(0x9ec8ff),1.-g)*sh*.42*calm+C(0xff6fa8)*s2*.16*calm;}
  else{float l=clamp(d1*mix(.62,1.08,deep)+.22*d2,0.,1.);c=pow(a,vec3(1.+1.5*(1.-l)))*(.86+.16*l);c+=C(0xffffff)*sh*.30*calm+C(0xffe0d0)*s2*.14*calm;}
  c=mix(c,dn(0xe6ecfb,0x090a20),pow(smoothstep(.70,1.,uv.y),1.5)*.9);
  O=vec4(show(c),1.);
}`,
};
