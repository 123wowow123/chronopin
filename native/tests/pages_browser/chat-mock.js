// Simulated conversations. No credentials, storage servers or message streams.
(() => {
  const params = new URLSearchParams(location.search);
  const viewer = Number(params.get('viewer')) || 1;
  window.cpChatAccount = Promise.resolve(viewer);
  window.cpLabel = window.pagePath = key => key;
  window.q = selector => document.querySelector(selector);
  window.visible = selector => !!q(selector)?.getClientRects().length;
  window.emit = (type, detail) => document.dispatchEvent(new CustomEvent(type, {detail}));
  window.EventSource = class extends EventTarget { close() {} };
  const users = [null,'@reader','@peer','@trader','@author','@seller','@blocked','@guest','@guest2','@found']
    .map((userName,id) => ({id,userName,pictureUrl:null}));
  const msg = (id,peer,senderId,body) => ({
    id,senderId,conversationId:100+peer,body,images:[],replyTo:null,listingId:null,
    utcCreatedDateTime:new Date(Date.now()-60000).toISOString(),unsent:false
  });
  const messages = {
    2:[msg(1,2,viewer,'Hi'),msg(3,2,2,location.protocol==='file:'?'<img src=x>':'What time should we meet?')],
    3:[msg(4,3,3,'Is the bicycle still for sale?')],
    4:[msg(5,4,viewer,'See you at the park!')],
    5:[msg(6,5,5,'How about tomorrow?')]
  };
  let nextId = 10;
  const unread = new Set([2]);
  const bicycle = {id:42,sellerId:3,title:'Road bike',description:'Lightweight alloy frame',status:'active',
    photos:[],price:125,currency:'USD',turns:7,throughMessageId:4,lastSenderId:3};
  const mock = window.mock = {
    users,viewer,messages,reads:[],posts:[],uploads:[],calls:[],errors:[],failNext:false,
    arrive(peer,body) {
      const message = msg(++nextId,peer,peer,body);
      (messages[peer] ||= []).push(message);
      unread.add(peer);
      emit('cp-dm',{kind:'message',with:users[peer],message});
      emit('cp-messages',{unreadCount:unread.size});
    },
    seen(peer,messageId) {
      mock.readReceipt = messageId;
      emit('cp-dm',{kind:'read',conversationId:100+peer,userId:peer,messageId});
    },
    remove(peer,message) {
      Object.assign(message,{unsent:true,body:'',images:[]});
      emit('cp-dm',{kind:'update',with:users[peer],message});
    },
    attach(selector) {
      const input=q(selector);
      const data=new DataTransfer();
      data.items.add(new File(['mock photo'],'draft.png',{type:'image/png'}));
      input.files=data.files;
      input.dispatchEvent(new Event('change',{bubbles:true}));
    }
  };
  addEventListener('error',e=>mock.errors.push(e.message));
  addEventListener('unhandledrejection',e=>mock.errors.push(String(e.reason)));
  window.fetch=async (url,init={})=>{
    const method=init.method||'GET';
    const {pathname:path,searchParams}=new URL(url,'https://fixture.invalid');
    mock.calls.push([url,method]);
    if(method==='GET' && path==='/api/users/me')return Response.json(users[mock.viewer]);
    if (method==='GET' && path==='/api/messages') {
      return Response.json({unreadCount:unread.size,conversations:Object.entries(messages)
        .filter(([,rows])=>rows.length)
        .map(([id,rows])=>({
          id:100+Number(id),other:users[id],lastMessage:rows.at(-1),unread:unread.has(Number(id)),
          online:id==='2',marketplace:id==='3',otherLastReadMessageId:id==='4'?5:null
        }))});
    }
    if (method==='GET' && path==='/api/messages/people') {
      return Response.json({people:users.slice(2).filter(user=>user.userName.includes(searchParams.get('q')))});
    }
    if (method==='GET' && path==='/api/listings/42')return Response.json({listing:bicycle});
    if (method==='POST' && path==='/api/listings/42/ratings') {
      bicycle.myRating=mock.rating=JSON.parse(init.body);
      return Response.json({rating:mock.rating});
    }
    if (method==='POST' && path==='/api/messages/media' && init.body instanceof FormData) {
      mock.uploads.push([...init.body.values()].find(f=>f instanceof File)?.name);
      return Response.json({name:'message/1-draft.png'},{status:201});
    }
    const match=path.match(/^\/api\/messages\/(\d+)(\/read|\/\d+(?:\/report)?)?$/);
    if(match && users[match[1]]) {
      const id=Number(match[1]), suffix=match[2], rows=messages[id]||=[];
      if(method==='GET' && !suffix) {
        const before=Number(searchParams.get('before'));
        return Response.json({
          with:users[id],online:id===2,blocked:id===6,conversationId:100+id,
          messages:rows.filter(m=>!before||m.id<before),hasMore:id===2&&before!==1,
          otherLastReadMessageId:mock.readReceipt??null,listings:id===3?[bicycle]:[]
        });
      }
      if(method==='POST' && suffix==='/read') {
        unread.delete(id);
        mock.reads.push(id);
        return new Response(null,{status:204});
      }
      if(method==='POST' && !suffix) {
        const input=JSON.parse(init.body);
        mock.posts.push({peer:id,...input});
        if(mock.failNext) {
          mock.failNext=false;
          return Response.json({message:'Unable to send.'},{status:503});
        }
        const message=msg(++nextId,id,viewer,input.body);
        message.images=input.images||[];
        const reply=rows.find(m=>m.id===input.replyToId);
        if(reply)message.replyTo={...reply,images:reply.images.length};
        rows.push(message);
        return Response.json({message},{status:201});
      }
      if(method==='DELETE' && suffix) {
        const message=rows.find(m=>m.id===Number(suffix.slice(1)));
        if(message?.senderId===viewer){
          Object.assign(message,{unsent:true,images:[],body:''});
          return Response.json({message});
        }
      }
      if(method==='POST' && suffix?.endsWith('/report')) {
        mock.report=JSON.parse(init.body);
        return new Response(null,{status:201});
      }
    }
    mock.errors.push([url,method]);
    return Response.json({},{status:404});
  };
})();
