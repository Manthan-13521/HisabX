// Map exact JSX input IDs to awaited selectors inside named passing scenarios.
// This establishes exercised selector evidence, not all values/branches of a control.
const fs=require('node:fs'),path=require('node:path'),crypto=require('node:crypto');
const [repo,evidence,matrixFile]=process.argv.slice(2);
const ts=require(path.join(repo,'node_modules/typescript'));
const matrix=JSON.parse(fs.readFileSync(matrixFile,'utf8'));
const passes=new Map();
for(const name of fs.readdirSync(evidence).filter(n=>n.endsWith('.json')&&!n.includes('coverage'))) {
 let j;try{j=JSON.parse(fs.readFileSync(path.join(evidence,name),'utf8'))}catch{continue}
 if(!Array.isArray(j?.cases))continue;
 for(const c of j.cases)if(c.status==='PASS'){const list=passes.get(c.name)||[];list.push(name);passes.set(c.name,list)}
}
const script=path.join(repo,'.agents/skills/hisab-qa/scripts/windows_workflows.cjs');
const code=fs.readFileSync(script,'utf8'),file=ts.createSourceFile(script,code,ts.ScriptTarget.Latest,true,ts.ScriptKind.JS);
const ids=new Map();
function visit(n){
 if(ts.isCallExpression(n)&&n.expression.getText(file)==='run'&&n.arguments.length>1&&ts.isStringLiteral(n.arguments[0])){
  const name=n.arguments[0].text;
  if(passes.has(name))for(const match of n.arguments[1].getText(file).matchAll(/['"]#([a-zA-Z][\w-]*)['"]/g)){
   const old=ids.get(match[1])||[];old.push({scenario:name,resultFiles:passes.get(name)});ids.set(match[1],old);
  }
 }
 ts.forEachChild(n,visit);
}visit(file);
let mapped=0;
for(const control of matrix.controls){
 const [relative,line]=control.id.split(':');const text=fs.readFileSync(path.join(repo,relative),'utf8');
 const jsx=ts.createSourceFile(relative,text,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);let id;
 function find(n){if((ts.isJsxOpeningElement(n)||ts.isJsxSelfClosingElement(n))&&jsx.getLineAndCharacterOfPosition(n.getStart()).line+1===Number(line)){
  const attr=n.attributes.properties.find(a=>ts.isJsxAttribute(a)&&a.name.getText(jsx)==='id');if(attr?.initializer&&ts.isStringLiteral(attr.initializer))id=attr.initializer.text;
 }ts.forEachChild(n,find)}find(jsx);
 if(id&&ids.has(id)){
  control.paths={...(control.paths||{}),exercised_selector:{status:'PASS',id,evidence:ids.get(id),scope:'Exact JSX id selected inside a passing scenario; all other values and conditional branches still require review'}};
  mapped++;
 }
}
matrix.harness_mapping_sha256=crypto.createHash('sha256').update(code).digest('hex');
fs.writeFileSync(matrixFile,JSON.stringify(matrix,null,2)+'\n');console.log(mapped+' exact input/select IDs mapped to scoped passing scenario evidence');
