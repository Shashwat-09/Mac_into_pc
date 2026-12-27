// Hills around still water at dusk. Mist walks between them.
#define GEO
static const float3 EYE=float3(0.,1.25,0.);static const float HOR=.44;
float3 ray(float2 px){float2 p=float2(px.x-.5*R.x,px.y-HOR*R.y)/R.y;return normalize(float3(p*.92,1.));}
float land(float2 p,int n){
  float mid=2.6+3.2*sin(p.y*.07+.4),wide=2.4+p.y*.23,m=smoothstep(wide*.55,wide*2.1,abs(p.x-mid)+1.6*gn(p*.11));
  float2 o=(p-float2(-1.5,30.))*float2(.2,.32);
  m=max(m,exp(-dot(o,o))*.36)*smoothstep(8.,20.,p.y+.35*abs(p.x));m=max(m-.09,0.)/.91;if(m<.002)return -.3;
  float a=.5,s=0.,w=1.;float2 q=p*.085+float2(4.2,1.7);
  [loop]for(int i=0;i<n;i++){float r=1.-abs(gn(q))*1.7;r*=r;s+=a*r*w;w=clamp(r*1.3,0.,1.);q=turned(q)*2.03+9.;a*=.47;}
  return m*(s*4.6+.3)-.32;
}
float3 geo(float2 px,out float up){
  float3 d=ray(px);up=0.;
  float t=3.,s=0.;bool hit=false;
  [loop]for(int i=0;i<200;i++){float3 q=EYE+d*t;if(q.y<-.05&&d.y<0.)break;float g=q.y-land(q.xz,6);if(g<.0008*t){hit=true;break;}s=max(g*.38,.004*t);t+=s;if(t>110.||q.y>6.)break;}
  if(!hit||(EYE+d*t).y<0.)return float3(0.,0.,-1.);
  float a=t-s,b=t;[loop]for(int n1=0;n1<6;n1++){float m=.5*(a+b);float3 q=EYE+d*m;if(q.y<land(q.xz,6))b=m;else a=m;}t=b;
  float3 q=EYE+d*t;float e=.0014*t+.003;
  float3 n=normalize(float3(land(q.xz-float2(e,0),9)-land(q.xz+float2(e,0),9),2.*e,land(q.xz-float2(0,e),9)-land(q.xz+float2(0,e),9)));
  return float3(n.x,n.z,t);
}
float3 sky(float3 d){
  float y=max(d.y,0.)/length(d.yz);
  float3 c=lerp(dn(0xffd9b8,0xd98a78),dn(0xefc6c4,0x7d5784),smoothstep(0.,.10,y));
  c=lerp(c,dn(0xb7c6dc,0x2f3a72),smoothstep(.05,.26,y));c=lerp(c,dn(0x9cc0de,0x0b1533),smoothstep(.2,.52,y));
  float s=max(dot(d,normalize(float3(.17,.035,1.))),0.);
  c+=dn(0xffd8a8,0xff9a66)*(pow(s,60.)*.32+pow(s,900.)*.5);
  float f=fbm(float2(d.x*1.6/(y+.3)+T*.0035,y*11.+T*.0012)+7.,5);
  c=lerp(c,c*.6+dn(0xffe9dc,0xc77f8e)*.52,smoothstep(.0,.4,f)*smoothstep(.02,.09,y)*(1.-smoothstep(.16,.36,y))*.75);
  return c;
}
float3 hill(float3 d,float4 g){
  float3 q=EYE+d*g.z,n=float3(g.x,sqrt(max(1.-g.x*g.x-g.y*g.y,0.)),g.y);
  float3 L1=normalize(float3(.55,.34,.62));
  float nl=max(dot(n,L1)*.85+.15,0.);
  float3 c=dn(0x56665f,0x2c3650)*(dn(0xffd2a6,0xff9d80)*nl*(D>.5?.55:1.25)+dn(0x93a8c4,0x3c4a80)*(.45+.35*n.y));
  float3 far=sky(normalize(float3(d.x,.02,d.z)))*lerp(1.,.86,D);
  float3 air=lerp(dn(0x8fa5bd,0x39436f),far,smoothstep(12.,75.,g.z));
  float m=fbm(float2(q.x*.16-T*.018,q.z*.10+T*.006),4)+.5*fbm(float2(q.x*.5-T*.03,q.y*2.4),3);
  float low=exp(-max(q.y-.12-.55*max(m,0.),0.)*2.6)*smoothstep(-.32,.36,m);
  c=lerp(c,air,1.-exp(-g.z*.026));
  return lerp(c,lerp(air,dn(0xffe6d6,0x9a86ac),.62),low*smoothstep(6.,26.,g.z)*.82);
}
float3 light(float2 px0,int2 at0){
  float3 d=ray(px0);float4 g=land_at(at0);
  if(g.z>0.)return hill(d,g);
  if(d.y>=0.)return sky(d);
  float t=EYE.y/-d.y,k=exp(-t*.05);float2 w=EYE.xz+d.xz*t;
  float2 v=float2(gn(w*float2(1.1,3.2)+float2(T*.10,T*.16)),gn(w*float2(1.7,4.6)+float2(-T*.12,T*.13)+40.));
  v+=.5*float2(gn(w*float2(3.7,9.)+T*.22),gn(w*float2(4.1,11.)-T*.2+9.))*k;
  float calm=smoothstep(-.3,.45,gn(w*float2(.12,.3)+float2(T*.01,3.)));
  float2 bend=v*float2(.012,.042)*lerp(.25,1.,calm)*(.35+k);
  // The mirrored ray walks over the land as the camera saw it.
  // Three times with more or less wave, so that its edge is torn softly.
  float3 c=0.,b=float3(w.x,0.,w.y),r=d;float part=0.,j=hash(px0)*.22;
  [loop]for(int n=0;n<3;n++){
    float k1=.08+.24*float(n)+j,s=.35,s0=0.,s1=0.;int top=0;float4 at=0.;float3 to=d;r=normalize(float3(d.x+bend.x*k1,abs(d.y+bend.y*k1)+.001,d.z));
    bool hit=false,seen=false;
    [loop]for(int i=0;i<18;i++){
      float3 e=b+r*s-EYE;float2 px=e.xy/e.z/.92*R.y+float2(.5*R.x,HOR*R.y);if(px.y>R.y&&!hit)break;
      px=clamp(px,0.,R-1.);float4 m=land_at(int2(int(px.x),int(R.y)-1-int(px.y)));bool in_=m.z>0.&&m.z<length(e);
      if(in_){at=m;to=e;}
      if(hit){if(in_)s1=s;else s0=s;s=.5*(s0+s1);if(i>top+6){seen=true;break;}}
      else if(in_){hit=true;s1=s;s=.5*(s0+s1);top=i;}
      else{s0=s;s*=1.7;if(s>90.||i>10)break;}
    }
    if(seen){c+=hill(normalize(to),at);part+=1.;}
  }
  if(part<3.)c+=sky(r)*(3.-part);
  c/=3.;
  float f=.12+.88*pow(1.-min(-d.y*1.35,1.),3.2);
  c=lerp(dn(0x4d7089,0x101c3c),c*.94,f);
  // Mist on the water, far out.
  float a=fbm(float2(w.x*.12-T*.016,w.y*.07+T*.005)+3.,4);
  return lerp(c,lerp(sky(normalize(float3(d.x,.02,1.))),dn(0xffe6d6,0x9a86ac),.35),smoothstep(-.1,.5,a)*smoothstep(8.,60.,t)*.6);
}
float3 over(float3 c,float2 px,float2 u){return c;}
