const startupHomeDelayMs=1500;

const connectionLabels={
  disconnected:['连接 iCloud','Connect iCloud'],
  restoring:['正在连接 iCloud…','Connecting to iCloud…'],
  reconnect:['重新连接 iCloud','Reconnect to iCloud'],
  offline:['iCloud 离线','iCloud offline'],
  connected:['iCloud 已连接','iCloud connected'],
};

export function showStartupHome({catalogue,english,openAccount,openItem}){
  const element=id=>document.getElementById('startup-'+id);
  const home=element('home'), account=element('account'), workspace=element('workspace');
  const search=element('search'), status=element('status'), results=element('results');
  let rows=null, opening=false;
  const text=(zh,en)=>english?en:zh;
  try{
    const saved=catalogue?JSON.parse(catalogue):null;
    if(Array.isArray(saved))rows=saved.filter(row=>Array.isArray(row)&&typeof row[0]==='string'&&typeof row[1]==='string');
  }catch{}
  element('brand').textContent=text('飞记','Fei Notes');
  element('heading').textContent=text('我的文档','My Documents');
  search.placeholder=text('搜索文档标题…','Search titles…');
  search.setAttribute('aria-label',search.placeholder);
  search.hidden=!Array.isArray(rows)||!rows.length;
  account.hidden=!openAccount;
  account.onclick=openAccount;

  function setConnection(connection){
    account.textContent=text(...connectionLabels[connection]);
    account.disabled=connection==='restoring';
  }
  workspace.textContent=text('打开工作区','Open workspace');
  workspace.onclick=()=>home.remove();

  function render(){
    const query=search.value.trim().toLocaleLowerCase();
    const matches=(rows??[]).filter(([,title])=>title.toLocaleLowerCase().includes(query)).slice(0,30);
    results.replaceChildren(...matches.map(([id,title,folder])=>{
      const li=document.createElement('li');
      const button=document.createElement('button');
      button.type='button';
      button.textContent=title;
      button.onclick=async()=>{
        if(opening)return;
        opening=true;
        status.textContent=text('正在打开…','Opening…');
        try{
          if(await openItem(id,folder)){home.remove();return;}
          status.textContent=text('此项目已不可用。','This item is no longer available.');
        }catch{
          status.textContent=text('无法打开，请刷新后重试。','Could not open. Reload to try again.');
        }finally{opening=false;}
      };
      li.append(button);
      return li;
    }));
    status.textContent=rows===null?text('正在读取文档目录…','Reading your library…'):
      matches.length?'':query?text('没有匹配的文档。','No matching documents.'):text('暂无文档。','No documents yet.');
  }
  search.oninput=render;
  render();
  const reveal=setTimeout(()=>{home.hidden=false;},startupHomeDelayMs);
  return {
    setConnection,
    ready(){
      clearTimeout(reveal);
      if(home.hidden||(!opening&&!search.value)){home.remove();return;}
      workspace.hidden=false;
    },
    failed(){
      clearTimeout(reveal);
      home.hidden=false;
      if(!opening)status.textContent=text('无法打开工作区，请刷新后重试。','Could not open the workspace. Reload to try again.');
    },
  };
}
