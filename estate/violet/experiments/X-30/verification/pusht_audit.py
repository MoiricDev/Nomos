#!/usr/bin/env python3
"""Independently recompute pose geometry and terminal overlap from frozen WKB."""
import hashlib,json,math,pathlib,statistics,sys
from shapely import wkb
from shapely.geometry import Polygon
from shapely.affinity import rotate,translate

# Public PushT goal silhouette, represented as one outline in world coordinates.
OUTLINE=[(-60,0),(60,0),(60,30),(15,30),(15,120),(-15,120),(-15,30),(-60,30)]
def shape(hexstr):
    result=wkb.loads(bytes.fromhex(hexstr))
    if result.is_empty or not result.is_valid or result.area <= 0: raise ValueError('invalid polygon')
    return result

def main():
    p=pathlib.Path(sys.argv[1]); mode=sys.argv[2]
    rows=[json.loads(x) for x in p.read_text().splitlines()]
    seeds=list(range(431000,431016)) if mode=='development' else list(range(431100,431132))
    if [r['seed'] for r in rows]!=seeds: raise ValueError('roster mismatch')
    checked=0; maxdiff=0; pose_error=0; gaps=[]
    for row in rows:
        for name in ('original','mirror'):
            r=row[name]; x,y,a=r['goal_pose']; goal=shape(r['goal_block_wkb']); start=shape(r['initial_block_wkb'])
            prescribed=translate(rotate(Polygon(OUTLINE),a,origin=(0,0),use_radians=True),x,y)
            pose_error=max(pose_error,goal.symmetric_difference(prescribed).area)
            branches=r['branches']
            if len(branches)!=4: raise ValueError('branch count')
            scores=[]
            for b in branches:
                end=shape(b['terminal_block_wkb']); iou=end.intersection(goal).area/end.union(goal).area
                if not math.isfinite(iou) or not 0<=iou<=1: raise ValueError('invalid IoU')
                maxdiff=max(maxdiff,abs(iou-b['iou'])); scores.append(iou); checked+=1
            gaps.append(max(scores)-min(scores))
    if maxdiff>1e-9 or pose_error>1e-6: raise ValueError('goal or score mismatch')
    print(json.dumps({'oracle_sha256':hashlib.sha256(p.read_bytes()).hexdigest(),'roots':len(rows),'branches_checked':checked,'max_iou_error':maxdiff,'max_goal_symmetric_difference_area':pose_error,'original_median_gap':statistics.median(gaps[::2])},sort_keys=True))
if __name__=='__main__': main()
