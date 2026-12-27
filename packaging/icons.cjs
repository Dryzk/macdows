// Generate the Macdows interlocking windows mark. Node 22+, no npm packages.
const z = require('node:zlib'), fs=require('node:fs');
process.chdir(__dirname);
function u32(n){const b=Buffer.alloc(4);b.writeUInt32BE(n);return b}
function chunk(key,data){
 const payload=Buffer.concat([Buffer.from(key),data]);
 return Buffer.concat([u32(data.length),payload,u32(z.crc32(payload))]);
}
function pixel(x,y){
 const box=(cx,cy,w,h,r)=>Math.hypot(Math.max(Math.abs(x-cx)-w/2+r,0),Math.max(Math.abs(y-cy)-h/2+r,0))<=r;
 if(!box(50,50,96,96,22))return [0,0,0,0];
 let col=[39+x*.55,120-y*.56,242];
 if(box(40,42,44,37,8)&&!box(40,42,32,25,3))col=[255,255,255];
 if(box(60,58,44,37,8)&&!box(60,58,32,25,3))col=[132,255,227];
 if(box(59,43,6,15,1))col=[255,255,255];
 return [...col,255];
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
