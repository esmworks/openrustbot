// [label, value] pairs or {label, value} objects, kept where the value is a number.
const pairs=(data)=>(data||[]).map((d)=>Array.isArray(d)?{label:d[0],value:d[1]}:d||{}).filter((d)=>isFinite(toNum(d.value)))
.map((d)=>({label:d.label===null||d.label===undefined?'':String(d.label),value:toNum(d.value)}));
// Several series over the same labels; one series from `data`. Past eight series the rest are summed as one, since a
// ninth colour would not be told apart.
const seriesOf=(o)=>{let labels,ss;
if(Array.isArray(o.series)){labels=(o.labels||[]).map((l)=>String(l===null||l===undefined?'':l));ss=o.series.map((s)=>({name:String(s.name===undefined?'':s.name),values:labels.map((_,i)=>toNum((s.values||[])[i]))}))}
else{const d=pairs(o.data);labels=d.map((x)=>x.label);ss=[{name:o.name||'',values:d.map((x)=>x.value)}]}
if(ss.length>8){const rest=ss.slice(7);ss=ss.slice(0,7).concat([{name:word('other'),values:labels.map((_,i)=>rest.reduce((t,s)=>t+(isFinite(s.values[i])?s.values[i]:0),0))}])}
return {labels,series:ss}};
const color=(i,n)=>n===1?'var(--lb-mark)':'var(--lb-s'+(i%8+1)+')';
const legend=(names)=>{const l=el('div','lb-legend');names.forEach((name,i)=>{const k=el('span','lb-key');const sw=el('span','lb-swatch');sw.style.background=color(i,names.length);k.append(sw,name);l.append(k)});return l};
const tipLines=(tip,title,lines)=>{tip.textContent='';tip.append(el('b','',title));for(const [name,value,c] of lines){const r=el('div','lb-tip-line');if(c){const sw=el('span','lb-swatch');sw.style.background=c;r.append(sw)}r.append(name?name+': ':'',value);tip.append(r)}tip.hidden=false};
const place=(tip,box,x,y)=>{const at=box.getBoundingClientRect();tip.style.left=Math.min(Math.max(x-at.left,tip.offsetWidth/2),at.width-tip.offsetWidth/2)+'px';tip.style.top=(y-at.top-6)+'px'};

// A clean step for the axis: 1, 2, 2.5 or 5 times a power of ten.
const nice=(x)=>{if(!(x>0))return 1;const p=Math.pow(10,Math.floor(Math.log10(x)));const f=x/p;return (f<=1?1:f<=2?2:f<=2.5?2.5:f<=5?5:10)*p};
// The value axis from lo0 to hi0 in about four clean steps.
const scale=(lo0,hi0)=>{const step=nice((hi0-lo0)/4);const lo=Math.floor(lo0/step)*step;let hi=Math.ceil(hi0/step)*step;if(hi===lo)hi=lo+step;
const ticks=[];for(let i=0;lo+i*step<=hi+step/2;i++)ticks.push(lo+i*step);return {lo,hi,step,ticks,y:(v)=>(v-lo)/(hi-lo)*100}};
const heightOf=(o)=>Math.max(120,Math.min(Number(o.height)||200,320));
// The frame of a column chart: ticks, gridlines and the plot its slots go in.
const columns=(s,height)=>{const wrap=el('div','lb-vbars');const ticks=el('div','lb-yticks');ticks.style.height=(height+14)+'px';
const plot=el('div','lb-plot');plot.style.height=height+'px';
for(const v of s.ticks){ticks.append(el('span','',compact(v,{})));const g=el('div','lb-gridline'+(Math.abs(v)<s.step/2?' lb-zero':''));g.style.bottom=s.y(v)+'%';plot.append(g)}
const slots=el('div','lb-slots');plot.append(slots);wrap.append(ticks,plot);return {wrap,plot,slots}};
// Labels thinned to every k-th, counted from the last so the latest always shows, so they never touch: by the room
// each one has, once the chart is laid out.
const xlabels=(labels)=>{const xs=el('div','lb-xlabels');const n=labels.length;const spans=labels.map(()=>xs.appendChild(el('span')));
const longest=Math.max(0,...labels.map((l)=>l.length));
const label=()=>{const room=xs.clientWidth/n;const every=room>0?Math.max(1,Math.ceil((longest*7+10)/room)):n<=12?1:Math.ceil(n/10);
spans.forEach((s,i)=>{s.textContent=(n-1-i)%every===0?labels[i]:''})};
label();if(typeof ResizeObserver==='function')new ResizeObserver(label).observe(xs);return xs};
const slotOf=(box,tip,label,lines,aria)=>{const s=el('div','lb-slot');s.tabIndex=0;s.setAttribute('role','img');s.setAttribute('aria-label',aria);
const show=()=>{tipLines(tip,label,lines);const r=(s.querySelector('.lb-bar,.lb-top')||s).getBoundingClientRect();place(tip,box,r.left+r.width/2,r.top)};
const hide=()=>{tip.hidden=true};
s.addEventListener('pointerenter',show);s.addEventListener('focus',show);s.addEventListener('pointerleave',hide);s.addEventListener('blur',hide);return s};

const bars=(o={})=>{const data=pairs(o.data);
const box=el('div','lb-chart');if(o.title)box.setAttribute('aria-label',o.title);
if(!data.length){box.append(empty('—'));return box}
const full=(v)=>number(v,{unit:o.unit,decimals:o.decimals});const short=(v)=>compact(v,{});
const n=data.length;const longLabels=data.reduce((s,d)=>s+d.label.length,0)/n>10;
if(o.horizontal||(o.horizontal===undefined&&longLabels)){const top=Math.max(...data.map((d)=>Math.abs(d.value)))||1;const h=el('div','lb-hbars');
for(const d of data){const r=el('div','lb-hbar');r.title=d.label+': '+full(d.value);const label=el('span','lb-hbar-label',d.label);label.title=d.label;
const track=el('span','lb-hbar-track');const fill=el('span','lb-hbar-fill');fill.style.width=(Math.abs(d.value)/top*100)+'%';track.append(fill);
r.append(label,track,el('span','lb-hbar-value',short(d.value)));h.append(r)}
box.append(h);return box}
const vals=data.map((d)=>d.value);const s=scale(Math.min(0,...vals),Math.max(0,...vals));const height=heightOf(o);
const {wrap,slots}=columns(s,height);
// Only the highest bar and the last one carry their number; the axis, the tooltip and the bar's name carry the rest.
let most=0;vals.forEach((v,i)=>{if(Math.abs(v)>Math.abs(vals[most]))most=i});
const labelled=o.labels==='all'?null:new Set(o.labels==='none'?[]:[most,n-1]);
const tip=el('div','lb-tip');tip.hidden=true;
data.forEach((d,i)=>{const slot=slotOf(box,tip,d.label,[['',full(d.value)]],d.label+': '+full(d.value));
const b=el('div','lb-bar'+(d.value<0?' lb-neg':''));b.style.bottom=s.y(Math.min(0,d.value))+'%';b.style.height='max('+(Math.abs(d.value)/(s.hi-s.lo)*100)+'%, '+(d.value===0?0:2)+'px)';slot.prepend(b);
if(!labelled||labelled.has(i)){const t=el('span','lb-bar-value',short(d.value));t.style.bottom=s.y(Math.max(0,d.value))+'%';slot.append(t)}
slots.append(slot)});
wrap.append(el('div'),xlabels(data.map((d)=>d.label)));box.append(wrap,tip);return box};

// Columns made of their parts (sales by stage each month): each part in its series' colour, a gap between parts, the
// total on the highest and the last column.
const stack=(o={})=>{const {labels,series}=seriesOf(o);const box=el('div','lb-chart');if(o.title)box.setAttribute('aria-label',o.title);
if(!labels.length){box.append(empty('—'));return box}
const full=(v)=>number(v,{unit:o.unit,decimals:o.decimals});const n=labels.length;
const totals=labels.map((_,i)=>series.reduce((t,x)=>t+Math.max(0,isFinite(x.values[i])?x.values[i]:0),0));
const s=scale(0,Math.max(0,...totals));const height=heightOf(o);const {wrap,slots}=columns(s,height);
let most=0;totals.forEach((v,i)=>{if(v>totals[most])most=i});const tip=el('div','lb-tip');tip.hidden=true;
labels.forEach((label,i)=>{const lines=series.map((x,j)=>[x.name,full(isFinite(x.values[i])?x.values[i]:0),color(j,series.length)]);
if(series.length>1)lines.push([word('total'),full(totals[i]),null]);
const slot=slotOf(box,tip,label,lines,label+': '+lines.map((l)=>l[0]+' '+l[1]).join(', '));let base=0,top=null;
series.forEach((x,j)=>{const v=Math.max(0,isFinite(x.values[i])?x.values[i]:0);if(!v)return;const seg=el('div','lb-seg');seg.style.background=color(j,series.length);
seg.style.bottom=s.y(base)+'%';seg.style.height=(v/(s.hi-s.lo)*100)+'%';base+=v;slot.append(seg);top=seg});if(top)top.classList.add('lb-top');
if(o.labels!=='none'&&(o.labels==='all'||i===most||i===n-1)){const t=el('span','lb-bar-value',compact(totals[i],{}));t.style.bottom=s.y(totals[i])+'%';slot.append(t)}
slots.append(slot)});
wrap.append(el('div'),xlabels(labels));box.append(wrap,tip);if(series.length>1)box.append(legend(series.map((x)=>x.name)));return box};

const SVG='http://www.w3.org/2000/svg';
const svg=(tag,attrs)=>{const e=document.createElementNS(SVG,tag);for(const k in attrs)e.setAttribute(k,String(attrs[k]));return e};
// Change over time: one line a series, 2px, the last point marked; a crosshair and a tooltip with every series at
// the label under the pointer. `area` fills under a single series.
const line=(o={})=>{const {labels,series}=seriesOf(o);const box=el('div','lb-chart');if(o.title)box.setAttribute('aria-label',o.title);
const all=series.flatMap((x)=>x.values).filter((v)=>isFinite(v));if(!labels.length||!all.length){box.append(empty('—'));return box}
const full=(v)=>isFinite(v)?number(v,{unit:o.unit,decimals:o.decimals}):'—';const n=labels.length;const height=heightOf(o);
const min=Math.min(...all),max=Math.max(...all);
// From zero when filled, or when zero is near enough to keep the lines' proportions honest.
const s=scale(o.area||(min>=0&&min<=max*0.5)?Math.min(0,min):min,Math.max(o.area?0:min,max));
const holder=el('div','lb-line');holder.style.height=(height+22)+'px';holder.tabIndex=0;holder.setAttribute('role','img');
holder.setAttribute('aria-label',(o.title?o.title+': ':'')+series.map((x)=>(x.name?x.name+' ':'')+labels[0]+' '+full(x.values[0])+' … '+labels[n-1]+' '+full(x.values[n-1])).join('; '));
const tip=el('div','lb-tip');tip.hidden=true;let at=-1;let geom=null;
const draw=()=>{const W=holder.clientWidth;if(!W)return;const left=Math.max(...s.ticks.map((v)=>compact(v,{}).length))*6.5+10,top=10,right=10,plotH=height-top;
const plotW=Math.max(10,W-left-right);const x=(i)=>left+(n===1?plotW/2:i*plotW/(n-1));const y=(v)=>top+(1-(v-s.lo)/(s.hi-s.lo))*plotH;
const g=svg('svg',{width:W,height:height+22,class:'lb-svg'});
for(const v of s.ticks){g.append(svg('line',{x1:left,x2:W-right,y1:y(v),y2:y(v),class:Math.abs(v)<s.step/2?'lb-zero':'lb-grid'}));const t=svg('text',{x:left-8,y:y(v)+4,'text-anchor':'end',class:'lb-tick'});t.textContent=compact(v,{});g.append(t)}
const every=Math.max(1,Math.ceil((Math.max(...labels.map((l)=>l.length))*7+10)/(plotW/Math.max(1,n-1||1))));
labels.forEach((l,i)=>{if((n-1-i)%every!==0)return;const t=svg('text',{x:x(i),y:height+16,'text-anchor':n>1&&i===n-1?'end':n>1&&i===0?'start':'middle',class:'lb-tick'});t.textContent=l;g.append(t)});
series.forEach((ser,j)=>{const c=color(j,series.length);let d='',pen=false;ser.values.forEach((v,i)=>{if(!isFinite(v)){pen=false;return}d+=(pen?'L':'M')+x(i).toFixed(1)+' '+y(v).toFixed(1);pen=true});
if(o.area&&series.length===1){const pts=ser.values.map((v,i)=>[i,v]).filter((p)=>isFinite(p[1]));if(pts.length>1)g.append(svg('path',{d:'M'+x(pts[0][0])+' '+y(Math.max(s.lo,0))+pts.map((p)=>'L'+x(p[0]).toFixed(1)+' '+y(p[1]).toFixed(1)).join('')+'L'+x(pts[pts.length-1][0])+' '+y(Math.max(s.lo,0))+'Z',fill:c,'fill-opacity':0.14,stroke:'none'}))}
g.append(svg('path',{d,fill:'none',stroke:c,'stroke-width':2,'stroke-linejoin':'round','stroke-linecap':'round'}));
let last=-1;ser.values.forEach((v,i)=>{if(isFinite(v))last=i});if(last>=0)g.append(svg('circle',{cx:x(last),cy:y(ser.values[last]),r:4,fill:c,class:'lb-ring'}));
if(series.length===1&&last>=0){const t=svg('text',{x:x(last)-6,y:y(ser.values[last])-9,'text-anchor':'end',class:'lb-end'});t.textContent=compact(ser.values[last],{});g.append(t)}});
const cross=svg('g',{class:'lb-cross',visibility:'hidden'});cross.append(svg('line',{x1:0,x2:0,y1:top,y2:top+plotH}));series.forEach((_,j)=>cross.append(svg('circle',{r:4,fill:color(j,series.length),class:'lb-ring'})));g.append(cross);
holder.replaceChildren(g);geom={x,y,left,plotW,cross};if(at>=0)show(at)};
const show=(i)=>{if(!geom)return;at=Math.max(0,Math.min(n-1,i));const {x,y,cross}=geom;cross.setAttribute('visibility','visible');cross.firstChild.setAttribute('x1',x(at));cross.firstChild.setAttribute('x2',x(at));
series.forEach((ser,j)=>{const dot=cross.childNodes[j+1];const v=ser.values[at];dot.setAttribute('visibility',isFinite(v)?'visible':'hidden');if(isFinite(v)){dot.setAttribute('cx',x(at));dot.setAttribute('cy',y(v))}});
tipLines(tip,labels[at],series.map((ser,j)=>[ser.name,full(ser.values[at]),series.length>1?color(j,series.length):null]));
const r=holder.getBoundingClientRect();const top=Math.min(...series.map((ser)=>isFinite(ser.values[at])?y(ser.values[at]):height));place(tip,box,r.left+x(at),r.top+top)};
const hide=()=>{at=-1;tip.hidden=true;if(geom)geom.cross.setAttribute('visibility','hidden')};
holder.addEventListener('pointermove',(e)=>{if(!geom)return;const r=holder.getBoundingClientRect();show(n===1?0:Math.round((e.clientX-r.left-geom.left)/(geom.plotW/(n-1))))});
holder.addEventListener('pointerleave',hide);holder.addEventListener('blur',hide);holder.addEventListener('focus',()=>show(n-1));
holder.addEventListener('keydown',(e)=>{if(e.key==='ArrowLeft'||e.key==='ArrowRight'){e.preventDefault();show((at<0?n-1:at)+(e.key==='ArrowLeft'?-1:1))}});
box.append(holder,tip);if(series.length>1)box.append(legend(series.map((x)=>x.name)));
requestAnimationFrame(draw);if(typeof ResizeObserver==='function')new ResizeObserver(draw).observe(holder);return box};

// Steps a count passes through (leads, offers, won): each against the first, with the share kept from the step before.
const funnel=(o={})=>{const data=pairs(o.data);const box=el('div','lb-chart');if(o.title)box.setAttribute('aria-label',o.title);
if(!data.length){box.append(empty('—'));return box}const top=Math.max(...data.map((d)=>d.value))||1;const g=el('div','lb-funnel');
data.forEach((d,i)=>{const label=el('span','lb-hbar-label',d.label);label.title=d.label;const track=el('span','lb-hbar-track');const fill=el('span','lb-hbar-fill');
fill.style.width=Math.max(0,d.value/top*100)+'%';track.append(fill);const prev=i?data[i-1].value:0;
g.append(label,track,el('span','lb-hbar-value',compact(d.value,{unit:o.unit})),el('span','lb-funnel-rate',i&&prev?fmt({style:'percent',maximumFractionDigits:0}).format(d.value/prev):''))});
box.append(g);return box};

// Shares of one whole as a ring, the total in its middle and each slice's label, share and amount beside it. Past
// eight slices the smallest are put together as one, and slices of nothing are left out.
const donut=(o={})=>{let data=pairs(o.data).filter((d)=>d.value>0);const box=el('div','lb-chart');if(o.title)box.setAttribute('aria-label',o.title);
if(!data.length){box.append(empty('—'));return box}
if(data.length>8){data=data.slice().sort((a,b)=>b.value-a.value);const rest=data.slice(7);data=data.slice(0,7).concat([{label:word('other'),value:rest.reduce((t,d)=>t+d.value,0)}])}
const sum=data.reduce((t,d)=>t+d.value,0);const r=40,c=2*Math.PI*r;const g=svg('svg',{viewBox:'0 0 100 100',class:'lb-donut-ring',role:'img'});
g.append(svg('circle',{cx:50,cy:50,r,fill:'none',class:'lb-donut-track','stroke-width':16}));let at=0;
data.forEach((d,i)=>{const len=d.value/sum*c;const gap=data.length>1?Math.min(1,len/3):0;const arc=svg('circle',{cx:50,cy:50,r,fill:'none',stroke:'var(--lb-s'+(i%8+1)+')','stroke-width':16,
'stroke-dasharray':Math.max(0,len-gap)+' '+(c-Math.max(0,len-gap)),'stroke-dashoffset':-at,transform:'rotate(-90 50 50)'});const t=svg('title',{});t.textContent=d.label+': '+number(d.value,{unit:o.unit});arc.append(t);g.append(arc);at+=len});
const ring=el('div','lb-donut-box');const mid=el('div','lb-donut-total');mid.append(el('b','',compact(o.total===undefined?sum:o.total,{unit:o.unit})));if(o.totalLabel)mid.append(el('span','',o.totalLabel));ring.append(g,mid);
const list=el('div','lb-donut-list');const pct=fmt({style:'percent',maximumFractionDigits:0});
data.forEach((d,i)=>{const sw=el('span','lb-swatch');sw.style.background='var(--lb-s'+(i%8+1)+')';const name=el('span','lb-donut-label',d.label);name.title=d.label;
list.append(sw,name,el('span','lb-funnel-rate',pct.format(d.value/sum)),el('span','lb-hbar-value',number(d.value,{unit:o.unit})))});
const wrap=el('div','lb-donut');wrap.append(ring,list);box.append(wrap);return box};

// A small line beside a figure: its way over time, without axes.
const spark=(values)=>{const vs=(values||[]).map(toNum);const ok=vs.filter((v)=>isFinite(v));const w=72,h=22;const g=svg('svg',{width:w,height:h,class:'lb-spark','aria-hidden':'true'});
if(ok.length<2)return g;const lo=Math.min(...ok),hi=Math.max(...ok);const x=(i)=>2+i*(w-4)/(vs.length-1);const y=(v)=>h-3-(hi===lo?0.5:(v-lo)/(hi-lo))*(h-6);
let d='',pen=false,last=-1;vs.forEach((v,i)=>{if(!isFinite(v)){pen=false;return}d+=(pen?'L':'M')+x(i).toFixed(1)+' '+y(v).toFixed(1);pen=true;last=i});
g.append(svg('path',{d,fill:'none',stroke:'var(--lb-mark)','stroke-width':1.5,'stroke-linejoin':'round'}),svg('circle',{cx:x(last),cy:y(vs[last]),r:2.5,fill:'var(--lb-mark)'}));return g};
