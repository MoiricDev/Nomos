import unittest
from repair_group_check import shape

class GroupChecks(unittest.TestCase):
    def test_renaming_slot_and_child_order(self):
        a={'choices':[['+','-'],['x','2']], 'ast':{'node':'binary','op':{'slot':0},
          'left':{'node':'value_slot','slot':1},'right':{'node':'literal','value':9}}}
        b={'choices':[['7','y'],['-','+']], 'ast':{'node':'binary','op':{'slot':1},
          'left':{'node':'literal','value':1},'right':{'node':'value_slot','slot':0}}}
        self.assertEqual(shape(a,'00',False),shape(b,'11',False))
        self.assertEqual(shape(a,'00',True),shape(b,'11',True))
        b['choices'][1]=['*','+']
        self.assertNotEqual(shape(a,'00',True),shape(b,'11',True))
    def test_branch_operands_and_branches_reorder(self):
        x={'node':'x'}; lit={'node':'literal','value':7}
        a={'choices':[], 'ast':{'node':'branch','test':{'op':{'fixed':'<'},'left':x,'right':lit},'then':x,'else':lit}}
        b={'choices':[], 'ast':{'node':'branch','test':{'op':{'fixed':'>='},'left':lit,'right':x},'then':lit,'else':x}}
        self.assertEqual(shape(a,'',False),shape(b,'',False))

if __name__=='__main__':unittest.main()
