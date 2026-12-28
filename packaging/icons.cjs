// Generate the folded M mark for the dashboard, Windows and macOS. Node 22+.
const z = require('node:zlib'), fs=require('node:fs');
process.chdir(__dirname);
function u32(n){const b=Buffer.alloc(4);b.writeUInt32BE(n);return b}
function chunk(key,data){
 const payload=Buffer.concat([Buffer.from(key),data]);
 return Buffer.concat([u32(data.length),payload,u32(z.crc32(payload))]);
}
function pixel(x, y) {
  // Continuous corners and a subtle edge highlight survive small Dock sizes.
  const distance = ((Math.abs(x-50)/47)**4 + (Math.abs(y-50)/47)**4)**0.25;
  if (distance > 1) return [0,0,0,0];
  const glow = Math.max(0, 1 - Math.hypot(x-15, y-4)/85);
  const rim = distance > .977 ? Math.max(0, 1-y/65)*42 : 0;
  let c = [47 + 0.36*x + glow*18 + rim, 52 + glow*90 + rim, 195 + glow*54 + x*.16 + rim];
  // A single folded ribbon. The right side changes colour at the seam.
  const segment = (ax,ay,bx,by) => {
    const dx=bx-ax, dy=by-ay;
    const t=Math.min(1,Math.max(0,((x-ax)*dx+(y-ay)*dy)/(dx*dx+dy*dy)));
    return Math.hypot(x-ax-t*dx,y-ay-t*dy);
  };
  const left=segment(22,67,32,33), middle=segment(32,33,50,58);
  const right=segment(68,33,78,67), top=segment(50,58,68,33);
  const d=Math.min(left,middle,top,right);
  if (d<13) c=c.map(v=>v*(1-.25*Math.max(0,1-(d-6)/7)));
  if (right<=7.25) c=[44+(y-33)*1.7,168+(y-33)*2,211+(y-33)*1.2];
  if (top<=7.25) c=[97+(58-y)*2,238+(58-y)*.6,226+(58-y)*.4];
  if (left<=7.25) c=[151+(y-33)*2.3,184+(y-33)*1.7,255];
  if (middle<=7.25) c=[255,255,255];
  return [...c.map(v=>Math.max(0,Math.min(255,v))),255];
}
function png(n) {
 const raw=Buffer.alloc(n*(n*4+1));
 for(let j=0;j<n;j++)for(let i=0;i<n;i++){
  let rgba=[0,0,0,0];
  for(let y=0;y<3;y++)for(let x=0;x<3;x++){
   const p=pixel((i+(x+.5)/3)*100/n,(j+(y+.5)/3)*100/n);
   for(let c=0;c<4;c++)rgba[c]+=p[c];
  }
  for(let c=0;c<4;c++)raw[j*(n*4+1)+1+i*4+c]=Math.round(rgba[c]/(c===3?9:rgba[3]/255));
 }
 const ihdr=Buffer.concat([u32(n),u32(n),Buffer.from([8,6,0,0,0])]);
 return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',ihdr),chunk('IDAT',z.deflateSync(raw)),chunk('IEND',Buffer.alloc(0))]);
}
const sizes=[16,32,48,64,128,256], images=sizes.map(png);
const dir=Buffer.alloc(6+16*sizes.length);dir[2]=1;dir[4]=sizes.length;
let offset=dir.length;
sizes.forEach((n,i)=>{
 let p=6+i*16;dir[p]=dir[p+1]=n;dir[p+4]=1;dir[p+6]=32;
 dir.writeUInt32LE(images[i].length,p+8);dir.writeUInt32LE(offset,p+12); offset+=images[i].length;
});
fs.writeFileSync('macdows.ico',Buffer.concat([dir,...images]));
fs.writeFileSync('macdows.png',png(1024));
