const maps=[],payloads=[],errors=[],mapFactory=L.map;
addEventListener('error',event=>errors.push(event.message));
addEventListener('unhandledrejection',event=>errors.push(String(event.reason)));
L.map=(...args)=>{const m=mapFactory(...args);maps.push(m);return m;};
window.confirm=()=>true;
window.prompt=text=>text==='Image URL'?'https://example.invalid/media':'Alt text';
let markedRead=false,readAttempts=0;
let movement=null,push=false,symbols=[];
const fakePush={endpoint:'https://example.invalid/test',toJSON(){return {endpoint:this.endpoint,keys:{p256dh:'test',auth:'test'}};},unsubscribe:async()=>true};
const fakeSW={pushManager:{getSubscription:async()=>null,subscribe:async()=>fakePush}};
Object.defineProperty(navigator,'serviceWorker',{value:{getRegistration:async()=>fakeSW,register:async()=>fakeSW,ready:Promise.resolve(fakeSW)}});
Object.defineProperty(window,'Notification',{value:{requestPermission:async()=>'granted'}});
Object.defineProperty(window,'PushManager',{value:{}});
const channels=[],subscriptions=[];
window.EventSource=class extends EventTarget{
  constructor(){super();channels.push(this);}
  close(){this.closed=true;}
  emit(type,data){this.dispatchEvent(new MessageEvent(type,{data:JSON.stringify(data)}));}
};
window.fetch=async(url,options)=>{
  if(url.startsWith('/api/live/')){
    subscriptions.push({url,pins:JSON.parse(options.body).pins});
    return new Response(null,{status:204});
  }
  if(url==='/api/pins/123/model-chart')return Response.json({
    pinned:'alpha',pinnedYear:2025,years:[2026,2025],publishedOn:'2026-12-28',points:[
      {name:'Alpha',key:'alpha',pinId:123,price:2,elo:1347,year:2025},
      {name:'Beta',key:'beta',pinId:124,price:0.4,elo:1320,year:2026,frontier:true}
    ]});
  if(url==='/api/pins/123/eci-chart')return Response.json({pinned:'a',points:[
    {key:'a',name:'Alpha',date:'2025-01-01',eci:140,open:true}
  ]});
  if(url==='/api/pins/123/param-chart')return Response.json({pinned:'b',points:[
    {key:'a',name:'A',date:'2025-01-01',params:2},
    {key:'b',name:'B',date:'2025-01-02',params:8,low:4,high:10},
    {key:'c',name:'C',date:'2025-01-03',params:9}
  ]});
  if(url==='/api/pins/123/time-horizon')return Response.json({pinned:'c',points:[
    {key:'a',name:'A',date:'2025-01-01',p80:{minutes:1},p50:{minutes:2}},
    {key:'b',name:'B',date:'2025-01-03',p80:{minutes:2},p50:{minutes:3}},
    {key:'d',name:'D',date:'2025-01-04',p80:{minutes:1}},
    {key:'c',name:'C',date:'2025-01-05',p80:{minutes:4}}
  ]});
  if(url==='/api/push')return Response.json({publicKey:'dGVzdA'});
  if(url==='/api/push/subscription'){
    push=options.method==='POST';return new Response(null,{status:204});
  }
  if(url.startsWith('/api/own-tickers')){
    if(options.method==='POST')symbols=JSON.parse(options.body).symbols;
    if(options.method==='DELETE')symbols=[];
    return Response.json({symbols});
  }
  if(url.startsWith('/api/move-alerts')){
    if(options.method==='POST'){movement=JSON.parse(options.body);movement.id=4;movement.subject=movement.symbol||movement.market;movement.label='QRS';}
    if(options.method==='DELETE')movement=null;
    return Response.json({premium:true,alerts:movement?[movement]:[]});
  }
  if(url==='/api/stocks/QRS')return Response.json({price:4,closes:[{day:'2026-02-02',close:4},{day:'2026-02-01',close:3}]});
  if(url==='/notifications/preview')return new Response(document.getElementById('notice-fixture').innerHTML);
  if(url.startsWith('/api/traders/recent?since='))return Response.json({locked:true,positions:[]});
  if(url==='/api/notifications/read'&&options.method==='POST'){
    if(++readAttempts===1)return new Response(null,{status:503});
    markedRead=true;
    return new Response(null,{status:204});
  }
  if(url==='/api/pins/123/series')return Response.json([{label:'Gasoline stocks',marked:'2026-01-01',units:'barrels',points:[{day:'2026-01-01',value:15},{day:'2026-01-08',value:20}],sourceUrl:'javascript:x'}]);
  if(url==='/api/pins/123/site-shape'){
    const features=[{type:'Feature',properties:{kind:'route',profile:[[0,1],[2,33]]},geometry:{type:'LineString',coordinates:[[0,45],[1,46]]}}];
    return Response.json({geojson:{features,districtRedraws:[{id:'NW',name:'Northwest',before:{features},after:{features}}]}});
  }
  if(url==='/upload/fetchUrl')return Response.json({success:1,file:{url:'https://example.invalid/mock.jpg'}});
  if(options?.method==='PUT'){
    payloads.push(JSON.parse(options.body));
    return Response.json({message:'Simulated response'},{status:400});
  }
  errors.push(String(url));
  throw Error('Unexpected request');
};
