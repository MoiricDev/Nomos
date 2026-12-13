import unittest
from pathlib import Path
from selector import Case, Variants, choose, components, eligibility, engine_from, plan

ENGINE=Path("/data/violet/x29-runs/h1/grader-upstream/question_engine.py")

def node(f,ids=(),args=()):
    return {"function":f,"inputs":list(ids),"value_inputs":list(args)}

def count(color,shape):
    return [node("scene"),node("filter_color",[0],[color]),node("filter_shape",[1],[shape]),node("count",[2])]

def detect(scene,p,gold):
    e=engine_from(ENGINE)
    native,dag,_=plan(p,e)
    return eligibility(e,native,dag,gold,Variants("A",{"objects":[{"shape":s,"color":c} for s,c in scene]}))

class Tests(unittest.TestCase):
    def test_focal_unique_defined(self):
        case=[("cube","blue"),("sphere","green")]
        self.assertEqual(detect(case,count("blue","cube"),"1")[1]["shape"],"cube")
        self.assertEqual(detect(case,count("blue","cube"),"7")[0],"invalid_or_source_disagreement")
        self.assertEqual(detect([("cube","blue")]*2,count("blue","cube"),"2")[0],"multiple_focal_objects")
    def test_shared_sphere_requires_every_nonsphere_edit_unchanged(self):
        self.assertEqual(detect([("sphere","blue"),("cylinder","red")],count("blue","sphere"),"1")[1]["shape"],"sphere")
        self.assertEqual(detect([("sphere","blue"),("cube","blue")],count("blue","sphere"),"1")[0],"sphere_control_changed_or_undefined")
    def test_same_cache_and_undefined_unique(self):
        p=[node("scene"),node("filter_shape",[0],["cube"]),node("unique",[1]),node("same_color",[2]),node("count",[3])]
        self.assertEqual(detect([("cube","blue"),("sphere","blue")],p,"1")[0],"no_unique_dual_witness")
    def test_skeleton_sharing_and_literal_erasure(self):
        e=engine_from(ENGINE)
        self.assertEqual(plan(count("red","cube"),e)[1],plan(count("gray","sphere"),e)[1])
        common=[node("scene"),node("count",[0]),node("equal_integer",[1,1])]
        split=[node("scene"),node("count",[0]),node("count",[0]),node("equal_integer",[1,2])]
        self.assertNotEqual(plan(common,e)[1],plan(split,e)[1])
    def test_no_asset_reuse_and_crossed_dependency(self):
        def mock(split,i,family,skel,root=None):
            return Case(split,i,i,str(i),"q","yes",family,"boolean",skel,{"shape":"cube"},root or split+str(i),str(i)+split)
        frame=[mock(s,i,1,"t") for s in ("A","B") for i in range(8)]
        blocks,_=choose(frame,b"x"*32,lambda q:q.file,{"0","1"})
        self.assertEqual(len(blocks),2)
        all_cases=[q for _,_,c in blocks for q in c]
        self.assertEqual(len({q.file for q in all_cases}),6)
        self.assertTrue(all(sum(q.split=="B" for q in c)==2 for _,_,c in blocks))
        cases=[mock("A",i,f,d) for i,(f,d) in enumerate([(1,"x"),(1,"y"),(2,"y"),(3,"z")])]
        labels=components([(c,c.file) for c in cases])
        self.assertEqual(labels[0],labels[2]); self.assertNotEqual(labels[0],labels[3])

if __name__=="__main__":
    unittest.main()
