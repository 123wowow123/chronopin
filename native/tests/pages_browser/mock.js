const maps=[],payloads=[],errors=[],mapFactory=L.map;
addEventListener('error',event=>errors.push(event.message));
addEventListener('unhandledrejection',event=>errors.push(String(event.reason)));
L.map=(...args)=>{const m=mapFactory(...args);maps.push(m);return m;};
window.confirm=()=>true;
window.prompt=text=>text==='Image URL'?'https://example.invalid/media':'Alt text';
window.fetch=async(url,options)=>{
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
