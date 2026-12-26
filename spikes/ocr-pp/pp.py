import sys
sys.path.insert(0,'lib')
import cv2 as cv, onnxruntime as ort,numpy as np,pyclipper,struct,time,yaml,math
from pathlib import Path
cv.setNumThreads(1)
opt=ort.SessionOptions()
opt.intra_op_num_threads=3
opt.inter_op_num_threads=1
opt.add_session_config_entry('session.intra_op.allow_spinning','0')
det,rec=[ort.InferenceSession(m+'.onnx',opt,providers=['CPUExecutionProvider']) for m in ['det','rec']]
chars=['']+yaml.safe_load(Path('rec.yml').read_text(encoding='utf8'))['PostProcess']['character_dict']+[' ']
assert len(chars)==18710
def detect(a):
 h,w=a.shape
 W,H=[max(32,round(n/32)*32) for n in (w,h)]
 x=cv.resize(a,(W,H)).astype('f')/255.
 x=(x[None]-np.array([.485,.456,.406],dtype='f')[:,None,None])/np.array([.229,.224,.225],dtype='f')[:,None,None]
 m=det.run(None,{'x':x[None]})[0][0,0]
 assert m.shape==(H,W)
 contours,_=cv.findContours(np.uint8(m>.2),cv.RETR_LIST,cv.CHAIN_APPROX_SIMPLE)
 boxes=[]
 for c in contours[:3000]:
  r=cv.minAreaRect(c)
  if min(r[1])<3:continue
  pts=cv.boxPoints(r)
  p,q=np.maximum(0,np.floor(pts.min(0)).astype(int));u,v=np.minimum([W,H],np.ceil(pts.max(0)).astype(int)+1)
  mask=np.zeros((v-q,u-p),'uint8')
  cv.fillPoly(mask,[(pts-[p,q]).astype('int32')],1)
  if cv.mean(m[q:v,p:u],mask)[0]<.45:continue
  clip=pyclipper.PyclipperOffset()
  clip.AddPath(pts.tolist(),pyclipper.JT_ROUND,pyclipper.ET_CLOSEDPOLYGON)
  wide=clip.Execute(cv.contourArea(pts)*1.4/cv.arcLength(pts,True))
  if len(wide)!=1:continue
  r=cv.minAreaRect(np.float32(wide[0]))
  if min(r[1])<5:continue
  pts=cv.boxPoints(r)
  pts=np.clip(np.round(pts*[w/W,h/H]),0,[w-1,h-1]).astype('f')
  l,t=sorted(sorted(pts,key=lambda p:p[0])[:2],key=lambda p:p[1])
  b,d=sorted(sorted(pts,key=lambda p:p[0])[2:],key=lambda p:p[1])
  cw=int(np.linalg.norm(l-b));ch=int(np.linalg.norm(l-t))
  if min(cw,ch)<=3:continue
  trans=cv.getPerspectiveTransform(np.float32([l,b,d,t]),np.float32([[0,0],[cw,0],[cw,ch],[0,ch]]))
  region=cv.warpPerspective(a,trans,(cw,ch),flags=cv.INTER_CUBIC,borderMode=cv.BORDER_REPLICATE)
  if ch/cw>=1.5:region=np.rot90(region)
  boxes.append((float(l[1]),float(l[0]),region))
 boxes.sort(key=lambda r:(r[0],r[1]))
 for j in range(1,len(boxes)):
  while j and abs(boxes[j][0]-boxes[j-1][0])<10 and boxes[j][1]<boxes[j-1][1]:
   boxes[j],boxes[j-1]=boxes[j-1],boxes[j];j-=1
 return [b[2] for b in boxes]
def recognize(crops):
 out=['']*len(crops)
 widths=[math.ceil(48*b.shape[1]/b.shape[0]) for b in crops]
 ids=np.argsort(widths)
 for offset in range(0,len(ids),6):
  idx=ids[offset:offset+6]
  W=max(320,widths[idx[-1]])
  arr=np.zeros((len(idx),3,48,W),'f')
  for j,i in enumerate(idx):
   w=widths[i]
   arr[j,:,:,:w]=cv.resize(crops[i],(w,48)).astype('f')/127.5-1
  pred=rec.run(None,{'x':arr})[0].argmax(-1)
  for j,i in enumerate(idx):
   line=pred[j]
   out[i]=''.join(chars[k] for k in line[np.r_[True,line[1:]!=line[:-1]]])
 return '\n'.join(out)
dest=Path('results/pp');dest.mkdir(parents=True,exist_ok=True)
for f in sorted(Path('../ocr-o1/w1').glob('*.gray')):
 stem=dest/f.stem
 if Path(str(stem)+'.ms').exists():continue
 data=f.read_bytes()
 w,h=struct.unpack('<II',data[:8])
 a=np.frombuffer(data,'uint8',offset=8).reshape(h,w)
 t=time.perf_counter()
 boxes=detect(a)
 td=time.perf_counter()
 result=recognize(boxes)
 end=time.perf_counter()
 Path(str(stem)+'.txt').write_text(result,encoding='utf8')
 Path(str(stem)+'.det').write_text(f'{len(boxes)}\t{1000*(td-t):.3f}')
 Path(str(stem)+'.ms').write_text(f'{1000*(end-t):.3f}')
 print(f.stem,len(boxes),round(end-t,2),result[:28] if f.stem.endswith('000') else '',flush=True)