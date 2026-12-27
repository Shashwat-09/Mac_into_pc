// Curtains of light over snow. By day the same sky just before the sun comes.
#define GEO
static const float3 EYE=float3(0.,1.1,0.);static const float HOR=.17;
float3 ray(float2 px){float2 p=float2(px.x-.5*R.x,px.y-HOR*R.y)/R.y;return normalize(float3(p*1.05,1.));}
float land(float2 p,int n){
  float m=.35+.65*smoothstep(2.,16.,abs(p.x-1.5+2.*gn(p*.09)));
  float a=.5,s=0.,w=1.;float2 q=p*.075+float2(11.2,3.4);
  [loop]for(int i=0;i<n;i++){float r=1.-abs(gn(q))*1.8;r*=r;s+=a*r*w;w=clamp(r*1.1,0.,1.);q=turned(q)*2.03+5.;a*=.42;}
  return m*pow(s,1.25)*7.6*smoothstep(10.,36.,p.y)*smoothstep(105.,62.,p.y)+.10*gn(p*.3);
}
float3 geo(float2 px,out float up){
  float3 d=ray(px);up=0.;
  float t=2.,s=0.;bool hit=false;
  [loop]for(int i=0;i<260;i++){float3 q=EYE+d*t;float g=q.y-land(q.xz,6);if(g<.0008*t){hit=true;break;}s=max(g*.26,.0035*t);t+=s;if(t>240.||q.y>9.)break;}
  if(!hit&&d.y>-.0015)return float3(0.,0.,-1.);   // below the horizon there is always ground
  float a=t-s,b=t;[loop]for(int n1=0;n1<6;n1++){float m=.5*(a+b);float3 q=EYE+d*m;if(q.y<land(q.xz,6))b=m;else a=m;}t=b;
  float3 q=EYE+d*t;float e=.0026*t+.004;
  float3 n=normalize(float3(land(q.xz-float2(e,0),7)-land(q.xz+float2(e,0),7),2.*e,land(q.xz-float2(0,e),7)-land(q.xz+float2(0,e),7)));
  return float3(n.x,n.z,t);
}
float3 sky(float3 d){
  float y=max(d.y,0.)/length(d.yz);
  float3 c=lerp(dn(0xffdccb,0x1d4a5c),dn(0xe6cbdc,0x12304e),smoothstep(0.,.13,y));
  c=lerp(c,dn(0xa6c8e6,0x0a1a38),smoothstep(.06,.34,y));c=lerp(c,dn(0x2c5c9f,0x040918),smoothstep(.26,.66,y));
  if(D>.5)return c;
  float f=fbm(float2(d.x*1.5/(y+.25)+T*.003,y*13.-T*.001)+3.,5);
  return lerp(c,C(0xffd9d6),smoothstep(.02,.4,f)*smoothstep(.03,.12,y)*(1.-smoothstep(.2,.42,y))*.7);
}
float curtain(float2 q){
  float t=T*.012;
  q+=1.1*float2(gn(q*.21+float2(t,2.)),gn(q*.19+float2(5.,-t)));
  float r=1.-abs(gn(q*float2(.30,.42)+float2(-t*.8,t*.5)))*5.6;
  if(r<=0.)return 0.;
  return pow(r,2.2)*(.35+.65*smoothstep(-.4,.5,gn(q*float2(3.1,1.4)+float2(t*6.,0.))))*smoothstep(-.42,.3,gn(q*.16+float2(20.+t,-t*.6)));
}
float3 glow(float3 d,float j){
  float up=d.y+.10;float3 s=0.;if(up<.03)return s;
  [loop]for(int i=0;i<20;i++){
    float k=(float(i)+j)/20.,v=curtain(d.xz/up*(.85+1.25*k))*smoothstep(0.,.10,k)*exp(-k*2.9);
    s+=v*lerp(lerp(dn(0x6af0b8,0x2cf09a),dn(0x7fe0f4,0x21b8c8),smoothstep(.1,.45,k)),dn(0xe08af0,0x9a48e8),smoothstep(.35,.95,k));
  }
  return s*(D>.5?.325:.42)*smoothstep(.03,.2,up);
}
float3 light(float2 px,int2 at){
  float3 d=ray(px);float4 g=land_at(at);
  if(g.z<0.){float3 c=sky(d),a=glow(d,hash(px))*(1.-lerp(.98,.84,D)*smoothstep(.66,.95,px.y/R.y));return c+a*(1.-(1.-D)*.8*c);}
  float3 q=EYE+d*g.z,n=float3(g.x,sqrt(max(1.-g.x*g.x-g.y*g.y,0.)),g.y);
  float sun=max(dot(n,normalize(float3(-.6,.3,.55))),0.),snow=smoothstep(.34,.80,n.y);
  float pulse=.8+.3*gn(float2(q.x*.08+T*.03,T*.02));
  float3 alb=lerp(dn(0x6a7da4,0x2a3550),dn(0xf2f5fb,0xc4d4ea),snow);
  float3 c=alb*(D>.5?C(0x2f9f86)*.34*pulse*(.10+.9*max(n.y*.5-n.z*1.1,0.))*lerp(.45,1.,smoothstep(3.,26.,g.z))+C(0x22305c)*.24:C(0xffb59a)*sun*1.15+C(0x7fa4d8)*(.38+.42*n.y));
  return lerp(c,sky(float3(d.x,.05,1.))*lerp(1.,.42,D),1.-exp(-g.z*.012));
}
float3 over(float3 c,float2 px,float2 u){
  float y=u.y;if(D<.5)return c;
  float dim=1.-smoothstep(.12,.5,max(c.g,c.b));
  for(int l=0;l<2;l++){
    float s=l==0?110.:210.;float2 p=px/R.y*s+float(l)*31.,i=floor(p);float k=hash(i+3.);
    if(k>=(l==0?.975:.955)){
      if(!bare(u))return c;
      float2 o=frac(p)-.5-.3*hash2(i);float r=R.y/s*Z,b=frac(k*977.);
      c+=lerp(float3(.75,.85,1.),float3(1.,.9,.8),frac(k*331.))*(l==0?.3+.7*b*b:.28*b)*smoothstep(1.25,.15,length(o)*r/(l==0?1.15:1.))*smoothstep(.2,.55,y)*dim*(.82+.18*sin(T*.6+k*900.));
    }
  }
  return c;
}
