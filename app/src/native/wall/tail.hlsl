// The passes. They come after the scene.
#ifdef GEO
struct Land{float4 n:SV_Target0;float t:SV_Target1;};
Land geo_pass(float4 pos:SV_Position){
  float up=0.;float3 g=geo(from_below(float2(pos.x,pos.y+Y)*Z),up);
  Land o;o.n=float4(g.xy*.5+.5,saturate(up*2.),0.);o.t=g.z;return o;
}
#endif
float4 light_pass(float4 pos:SV_Position):SV_Target{pos.y+=Y;return float4(show(light(from_below(pos.xy),int2(pos.xy))),1.);}
// Smooths the steps along a ridge: a mean along the edge, only where there is an edge. A: the raw strip, from row Y on.
float4 tidy_pass(float4 pos:SV_Position):SV_Target{
  float2 e=1./float2(R.x,W),u=float2(pos.x,pos.y-Y)*e;float3 o=A.SampleLevel(soft,u,0).rgb,w=float3(.3,.59,.11);
  float n=dot(A.SampleLevel(soft,u-float2(0.,e.y),0).rgb,w),s=dot(A.SampleLevel(soft,u+float2(0.,e.y),0).rgb,w),r=dot(A.SampleLevel(soft,u+float2(e.x,0.),0).rgb,w),l=dot(A.SampleLevel(soft,u-float2(e.x,0.),0).rgb,w);
  float2 g=float2(r-l,s-n);float k=length(g);
  if(k>.035){float2 v=float2(-g.y,g.x)/k*e;o=lerp(o,(A.SampleLevel(soft,u+v*.6,0).rgb+A.SampleLevel(soft,u-v*.6,0).rgb+A.SampleLevel(soft,u+v*1.5,0).rgb+A.SampleLevel(soft,u-v*1.5,0).rgb)*.25,smoothstep(.035,.1,k)*.85);}
  return float4(o,1.);
}
// From the colours of the scene to those that this screen makes of them. The cube has its first and last points right on 0 and 1.
Texture3D<float4> Cube : register(t5);
float3 on_screen(float3 c){return P>0.?Cube.SampleLevel(soft,saturate(c)*(P-1.)/P+.5/P,0).rgb:c;}
// The screen: between two key pictures, with grain at full size, so that long gradients have no steps.
Texture2D<float4> K0 : register(t3); Texture2D<float4> K1 : register(t4);
float4 last_pass(float4 pos:SV_Position):SV_Target{
  float2 u=pos.xy/R,px=from_below(pos.xy);
  int i=((int(u.y*G.y)+1)*STRIPS-1)/int(G.y);
  float3 o=over(lerp(K0.SampleLevel(soft,u,0).rgb,K1.SampleLevel(soft,u,0).rgb,K[i>>2][i&3]),px,px/R);
  float n=hash(px)+hash(px.yx+371.)-1.;
  return float4(on_screen(o+n*(1.6+2.*(1.-abs(2.*dot(o,.333)-1.)))/255.),1.);
}
