// Bounded BC4/BC5 reference compute decoder. No Wave64 requirements.
// Stream scheduling, rANS arithmetic and history are exact integer operations.
#define LOW (1u << 24)
#define RANK4 65536u
#define RANK5 65792u
#define DICT4 66048u
#define DICT5 69108u
#define RS "RootConstants(num32BitConstants=4,b0), SRV(t0), SRV(t1), UAV(u0)"
cbuffer Settings : register(b0) { uint bc_format; uint source_bytes; uint block_count; uint round_limit; };
ByteAddressBuffer source_data : register(t0);
ByteAddressBuffer tables : register(t1);
RWByteAddressBuffer result : register(u0);
struct Lane { uint x,left,model,state,need,stalled; int latch,symbol; };
groupshared uint history_ep[256];
groupshared uint2 history_ix0[256];
groupshared uint2 history_ix1[256];
uint byte_at(uint p) { return (source_data.Load(p & ~3u) >> ((p & 3u)*8u)) & 255u; }
uint zigzag(uint x) { return ((x>>1) ^ (0u-(x&1u))) & 255u; }
uint interleave(uint a,uint b) {
 uint v=0;
 [unroll] for(uint k=0;k<4;k++) v|=((a>>k)&1u)<<(2*k) | ((b>>k)&1u)<<(2*k+1);
 return v;
}
bool step_lane(inout Lane l,uint width) {
 bool valid=true;
 uint phase=l.state&3u;
 if(phase!=3u) {
  if(l.latch>=0) {
   uint b=(uint)l.latch;
   l.latch=-1;
   l.need=1;
   if(phase==0) {
    l.model=(width-(b>>6))*16+(b&15u);
    l.left=0;
    l.state=(b&48u)|1u;
   } else if(phase==1 && (l.state&32u)!=0) {
    l.left=b;
    l.state=(l.state&48u)|2u;
   } else if(phase==1) {
    l.left=b+1;
    l.state=(l.state&48u)|3u;
   } else {
    l.left=((b<<8)|l.left)+257;
    l.state=(l.state&48u)|3u;
   }
  }
 } else {
  uint x=l.x;
  if(x<LOW && l.latch>=0) {
   uint b=(uint)l.latch;
   l.latch=-1;
   l.left--;
   x=(x<<8)|b;
  }
  l.need=(l.left!=0 && l.latch<0)?1u:0u;
  if(x>LOW) {
   uint slot=x&65535u;
   uint base=(l.model&127u)*512u;
   uint win=slot>>8;
   uint bucket=(tables.Load(base+256u+(win&~3u))>>((win&3u)*8u))&15u;
   uint4 e=0;
   bool found=false;
   [loop] for(uint tries=0;tries<16;tries++) {
    e=tables.Load4(base+bucket*16u);
    if((e.z&65535u)>=slot) {found=true;break;}
    bucket=(bucket+1u)&15u;
   }
   if(found) {
    uint offset=slot-(e.y&65535u);
    uint a0=offset&65535u;
    uint a1=offset>>16;
    uint b0=e.x&65535u;
    uint b1=e.x>>16;
    // Exact high half of a 32x32 product using 16-bit limbs.
    uint w0=a0*b0;
    uint t=a1*b0+(w0>>16);
    uint w1=t&65535u;
    uint w2=t>>16;
    w1=a0*b1+w1;
    uint hi=a1*b1+w2+(w1>>16);
    uint q=hi+offset*e.w;
    l.symbol=(int)(((e.z>>16)+q)&255u);
    l.x=((x>>16)-q)*(e.y>>16)+offset;
   } else valid=false;
  } else if(l.left!=0) l.x=x;
  else {
   l.state&=48u;
   l.need=l.latch<0?1u:0u;
   if((l.state&16u)!=0) l.x=0;
  }
 }
 return valid;
}
void pick(uint i,uint r,out uint ep,out uint2 ix0,out uint2 ix1) {
 ep=0;ix0=0;ix1=0;
 if(r==0) return;
 if(r<=i) {uint k=(i-r)&255u;ep=history_ep[k];ix0=history_ix0[k];ix1=history_ix1[k];return;}
 uint k=r-i-1;
 if(bc_format==4) {uint3 d=tables.Load3(DICT4+k*12u);ep=d.x;ix0=d.yz;}
 else {uint a=DICT5+k*20u;ep=tables.Load(a);ix0=tables.Load2(a+4);ix1=tables.Load2(a+12);}
}
uint get3(uint2 x,uint p) {
 uint b=p*3u;
 if(b>=32) return (x.y>>(b-32))&7u;
 uint v=x.x>>b;
 if(b>29) v|=x.y<<(32-b);
 return v&7u;
}
void put3(inout uint2 x,uint b,uint v) {
 if(b>=32) x.y|=v<<(b-32);
 else {x.x|=v<<b;if(b>29)x.y|=v>>(32-b);}
}
[RootSignature(RS)]
[numthreads(1,1,1)]
void main(uint3 dispatch_id:SV_DispatchThreadID) {
 if(any(dispatch_id!=0)) return;
 result.Store4(0,uint4(1,0,0,0));
 Lane lanes[12] = (Lane[12])0;uint record[24] = (uint[24])0;
 [unroll] for(uint j=0;j<12;j++) {lanes[j].x=0;lanes[j].left=0;lanes[j].model=0;lanes[j].state=0;lanes[j].need=1;lanes[j].stalled=0;lanes[j].latch=-1;lanes[j].symbol=-1;}
 uint pos=0,rounds=0;
 uint per=bc_format==4?1u:2u;
 [loop] for(uint block=0;block<block_count;block++) {
  uint done=0,sub=0,idle=0;
  [loop] while(sub<per) {
   if(rounds++>=round_limit) {result.Store(0,2);return;}
   uint taken=0;bool moved=false;
   [loop] for(uint j=0;j<12;j++) {
    uint width=bc_format==4?(j<4?7u:5u):(j<2?3u:(j<4?7u:5u));
    uint before=taken;
    if(lanes[j].stalled==0) {if(!step_lane(lanes[j],width)) {result.Store(0,3);return;}}
    bool waiting=lanes[j].symbol>=0 && (done&(1u<<j))!=0;
    if(lanes[j].need!=0 && !waiting && taken<8 && pos<source_bytes) {lanes[j].latch=(int)byte_at(pos++);taken++;}
    lanes[j].stalled=((lanes[j].need!=0 && before>=8)||waiting)?1u:0u;
    if(lanes[j].stalled==0 && lanes[j].symbol>=0) {record[j*per+sub]=(uint)lanes[j].symbol;lanes[j].symbol=-1;done|=1u<<j;moved=true;}
   }
   if(done==4095u) {done=0;sub++;moved=true;}
   if(taken>0 || moved) idle=0;else if(++idle>3) return;
  }
  uint delta=per==1?record[0]:interleave(record[0],record[1]);
  uint ir=per==1?record[1]:interleave(record[2],record[3]);
  uint er=(ir+zigzag(delta))&255u;
  uint ep_ref,ignored;uint2 ep_ix0,ep_ix1,old0,old1;
  pick(block,er,ep_ref,ep_ix0,ep_ix1);
  pick(block,ir,ignored,old0,old1);
  uint ep=0;
  [unroll] for(uint k=0;k<4;k++) if(k<per*2) ep|=(((ep_ref>>(k*8))+zigzag(record[2*per+k]))&255u)<<(k*8);
  uint2 linear0=0,linear1=0;
  [loop] for(uint channel=0;channel<per;channel++) {
   uint2 previous=channel==0?old0:old1;
   uint2 linear_indices=0,packed=uint2(((ep>>(channel*16))&65535u)^0x8080u,0);
   uint rank_base=bc_format==4?RANK4:RANK5;
   [unroll] for(uint p=0;p<16;p++) {
    uint rank=tables.Load(rank_base+(record[4*per+channel*8+p/2]&63u)*4u);
    uint value=(get3(previous,p)+((rank>>((p&1u)*3u))&7u))&7u;
    put3(linear_indices,p*3,value);
    uint code=value==0?0u:(value==7?1u:value+1u);
    put3(packed,16+p*3,code);
   }
   if(channel==0)linear0=linear_indices;else linear1=linear_indices;
   result.Store2(16+block*(per*8)+channel*8,packed);
  }
  history_ep[block&255u]=ep;history_ix0[block&255u]=linear0;history_ix1[block&255u]=linear1;
 }
 result.Store4(0,uint4(0,pos,block_count,rounds));
}
