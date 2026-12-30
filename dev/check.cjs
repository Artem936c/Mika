#!/usr/bin/env node
/* Проверки исходной Мики из корня рабочего дерева. Установка и запуск приложений выполняются отдельно. */
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const cp = require('node:child_process');
const root = path.resolve(__dirname, '..');
const windows = process.platform === 'win32';
const mode = process.argv[2] || 'doctor';
const base = '47a4b7b9a0c6517aa40d54897452910c4c7f0f2b';

function child(command, args, capture = false) {
  // Только фиксированные команды npm. Обычный spawn .cmd на Windows не поддерживается.
  if (command === 'npm' && windows) {
    const line = ['npm.cmd', ...args].join(' ');
    if (!/^[a-zA-Z0-9. -]+$/.test(line)) throw Error('Неожиданные параметры npm');
    command = process.env.ComSpec || 'cmd.exe';
    args = ['/d', '/s', '/c', line];
  }
  return cp.spawnSync(command, args, {cwd:root, encoding:'utf8', windowsHide:true,
      stdio:capture?'pipe':'inherit',timeout:capture?30000:undefined});
}
function run(command,...args) {
  console.log('\n> '+[command,...args].join(' '));
  const result = child(command,args);
  if (result.error || result.status !== 0) throw Error(result.error?.message || command+' завершился с кодом '+result.status);
}
function read(name) {return fs.readFileSync(path.join(root,name),'utf8')}
function source() {
  for (const f of ['Cargo.toml','Cargo.lock','rust-toolchain.toml','frontend/package-lock.json',
                   'crates/mika-core/src/task.rs','crates/mika-gui/tauri.conf.json','frontend/src/lib/Avatar.svelte']) {
    if (!fs.existsSync(path.join(root,f))) throw Error('Нужна рабочая копия исходников. Нет '+f);
  }
  const versions = [read('Cargo.toml').match(/^version = "([^"]+)"/m)?.[1],
    JSON.parse(read('frontend/package.json')).version, JSON.parse(read('crates/mika-gui/tauri.conf.json')).version];
  if(!versions[0]||new Set(versions).size!==1)throw Error('Сверьте версии Cargo, frontend и Tauri '+versions.join(' / '));
  console.log('Мика '+versions[0]+' · '+process.platform+' '+process.arch+' · '+process.version);
}
function doctor(){
  source();
  let missing=0;
  for(const [cmd,arg] of [['git','--version'],['npm','--version'],['rustc','--version'],['cargo','--version'],['cargo','fmt'],['cargo','clippy']]){
    const result=child(cmd, arg.startsWith('--')?[arg]:[arg,'--version'], true);
    if(result.status!==0){missing++; console.error('Не удалось вызвать '+cmd+' '+arg);continue}
    console.log(cmd+' '+arg+'   '+result.stdout.trim().split('\n')[0]);
  }
  if(Number(process.versions.node.split('.')[0])<24) console.warn('Для сопоставимости с исходной сборкой рекомендуется Node.js 24.');
  if(fs.existsSync(path.join(root,'.git'))){
    const rev=child('git',['rev-parse','--short','HEAD'],true);
    if(!rev.status) console.log('Рабочая ревизия '+rev.stdout.trim());
    const parent=child('git',['merge-base','--is-ancestor',base,'HEAD'],true);
    if(parent.status!==0)console.warn('Не удалось подтвердить исходную ревизию. Проверьте историю или глубину клонирования.');
    const cfg=child('git',['remote','get-url','--push','origin'],true);
    if(!cfg.status && !/github\.com[:/]Artem936c\/Mika(?:\.git)?\/?$/i.test(cfg.stdout.trim())){
      console.warn('Адрес для отправки отличается от Artem936c/Mika. Сверьте git remote -v.');
    }
  } else console.log('Архив без .git. Для контроля изменений удобнее клон.');
  if(windows){
    const host=child('rustc',['-vV'],true).stdout||'';
    if(!host.includes('windows-msvc'))console.warn('Проверьте выбор toolchain MSVC.');
    const vs=path.join(process.env['ProgramFiles(x86)']||'C:\\Program Files (x86)','Microsoft Visual Studio','Installer','vswhere.exe');
    const vc=child(vs,['-latest','-products','*','-requires','Microsoft.VisualStudio.Component.VC.Tools.x86.x64','-property','installationVersion'],true);
    if(vc.status || !vc.stdout?.trim())console.warn('vswhere не подтвердил инструменты Visual C++. Проверьте Build Tools и Windows SDK.');
    else console.log('Visual C++ обнаружен, Visual Studio '+vc.stdout.trim());
    console.log('WebView2, SDK и системные события проверяются при реальном запуске приложения.');
  } else console.log('Вне Windows доступны интерфейс, ядро, провайдеры и автономные примеры.');
  if(!fs.existsSync(path.join(root,'frontend','node_modules')))console.log('Для интерфейса один раз выполните npm --prefix frontend ci');
  if(missing)throw Error('Недоступно инструментов — '+missing);
}
function frontend(){
  run('npm','--prefix','frontend','test');
  run('npm','--prefix','frontend','run','check');
  run('npm','--prefix','frontend','run','build');
}
function rust(full) {
  const set=full?['--workspace']:['-p','mika-core','-p','mika-providers','-p','mika-tools'];
  run('cargo','fmt','--all','--check');
  run('cargo','clippy','--locked',...set,'--all-targets','--','-D','warnings');
  run('cargo','test','--locked',...set);
}
function main(){
  if(mode==='doctor')return doctor();
  if(!['cases','frontend','core','portable','windows'].includes(mode))throw Error('Режимы — doctor, cases, frontend, core, portable, windows');
  if(mode==='windows'&&!windows)throw Error('Полный прогон требует Windows. Для текущей ОС доступен portable.');
  source();
  if(['portable','windows','cases'].includes(mode))run(process.execPath,'--test','dev/fixtures.test.cjs','dev/profile.test.cjs');
  if(['portable','windows','frontend'].includes(mode))frontend();
  if(['portable','windows','core'].includes(mode))rust(mode==='windows');
}
try { main(); } catch(error){ console.error(error.message);process.exitCode=1; }
