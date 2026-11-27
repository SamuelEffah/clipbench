import shutil
import subprocess
import unittest
from pathlib import Path


@unittest.skipUnless(shutil.which('node'), "node isn't installed")
class SavedLoadingPerformance(unittest.TestCase):
    def test_loading_saved_hydrates_cached_cuts_without_requesting_encodes(self):
        source = (Path(__file__).resolve().parents[1] / 'scripts/clipper_ui/app.js').read_text()
        load = 'async function loadAssets(' + source.split('async function loadAssets(', 1)[1].split('\nasync function refreshLibrary(', 1)[0]
        script = r'''
const assert=require('node:assert/strict');
let renders=0,refreshes=0,fail=false;
const state={favorites:[]};
const favorites=Array.from({length:300},(_,i)=>({id:String(i),cut_id:i===0?"cached":null}));
const cutIds=new Map(),cutKey=c=>c.id,projectQuery=()=>'?project=test';
const refreshLibrary=async()=>refreshes++;
const api=async path=>{
  assert.equal(path,"/api/favorites?project=test&include_cuts=1");
  if(fail)throw Error('offline');
  return favorites;
};
const requestCut=()=>assert.fail("loading Saved must not start an encode");
const renderFavs=()=>renders++;
''' + load + r'''
(async()=>{
await loadAssets();
assert.equal(renders,1);
assert.equal(refreshes,1);
assert.equal(state.favorites.length,300);
assert.ok(state.favorites.every(clip=>!("cut_id" in clip)));
assert.deepEqual([...cutIds],[["0","cached"]]);
fail=true;await loadAssets();assert.deepEqual(state.favorites,[]);
})().catch(e=>{console.error(e);process.exitCode=1;});
'''
        result = subprocess.run(['node', '-e', script], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
