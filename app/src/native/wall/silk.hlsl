// Cloth made of light: long folds, lit from two sides, colours that change along them.
float fold(float x){x=frac(x);float s=x<.62?x/.62:(1.-x)/.38;return s*s*(3.-2.*s);}
float2 bent(float2 p){
  float t=T*.012;
  p+=.34*float2(gn(p*.55+float2(t,1.3)),gn(p*.5+float2(7.1,-t)));
  p+=.10*float2(gn(p*1.3+float2(3.,t*1.4)),gn(p*1.2+float2(-t*1.2,9.)));
  return p;
}
float height(float2 p){
  p=bent(p);
  float t=T*.007,u=p.y*1.05+p.x*.62+.30*sin(p.x*1.25+1.1+t*3.),v=p.x-.35*p.y;
  float a=.55+.45*sin(v*1.1+.6+t*2.);
  return .60*fold(u*1.15+t)+.26*a*fold(u*2.7-t*1.6+.25*sin(v*1.7))+.10*(1.-a)*fold(u*5.3+.3+.35*sin(v*1.3+t*4.));
}
float3 light(float2 px,int2 at){
  float2 uv=px/R,p=(px-.5*R)/R.y*1.25;
  float e=.012,h=height(p),hx=height(p+float2(e,0))-h,hy=height(p+float2(0,e))-h;
  float calm=smoothstep(1.,.62,uv.y);
  float3 n=normalize(float3(-hx/e*.34*calm,-hy/e*.34*calm,1.));
  float2 q=bent(p*.8);
  float g=clamp(.5+.42*(q.x*.55-q.y*.75)+.12*sin(T*.01),0.,1.),j=.5+.5*sin(q.x*1.4+q.y*2.1+T*.013);
  float3 a=lerp(dn(0xc9dbff,0x10185a),dn(0xd6c6fb,0x3a2496),smoothstep(0.,.42,g));
  a=lerp(a,dn(0xffc2cf,0xa02c84),smoothstep(.34,.7,g));a=lerp(a,dn(0xffd59e,0xff8450),smoothstep(.62,1.,g));
  a=lerp(a,dn(0xa4e9f2,0x0a86a8),j*j*lerp(.55,.85,D)*(1.-g));
  float3 L1=normalize(float3(-.55,.62,.62)),K2=normalize(float3(.8,-.35,.5));
  float d1=max(dot(n,L1),0.),d2=max(dot(n,K2),0.),deep=smoothstep(.0,.85,h);
  float sh=pow(max(dot(n,normalize(L1+float3(0,0,1))),0.),22.),s2=pow(max(dot(n,normalize(K2+float3(0,0,1))),0.),26.);
  float3 c;
  if(D>.5){c=a*(.10+.95*d1*lerp(.35,1.,deep)+.35*d2);c+=lerp(C(0xffb48a),C(0x9ec8ff),1.-g)*sh*.42*calm+C(0xff6fa8)*s2*.16*calm;}
  else{float l=clamp(d1*lerp(.62,1.08,deep)+.22*d2,0.,1.);c=pow(a,1.+1.5*(1.-l))*(.86+.16*l);c+=C(0xffffff)*sh*.30*calm+C(0xffe0d0)*s2*.14*calm;}
  return lerp(c,dn(0xe6ecfb,0x090a20),pow(smoothstep(.70,1.,uv.y),1.5)*.9);
}
float3 over(float3 c,float2 px,float2 u){return c;}
