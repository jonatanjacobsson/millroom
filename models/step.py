from OCP.STEPControl import STEPControl_Reader
from OCP.BRepBndLib import BRepBndLib
from OCP.Bnd import Bnd_Box

r = STEPControl_Reader()
r.ReadFile("models/journeyman.step")
r.TransferRoots()
s = r.OneShape()
b = Bnd_Box()
BRepBndLib.Add_s(s, b)
print(b.CornerMin().Coord(), b.CornerMax().Coord())
from OCP.BRepMesh import BRepMesh_IncrementalMesh
from OCP.StlAPI import StlAPI_Writer

BRepMesh_IncrementalMesh(s, 0.25, False, 0.35, True)
writer = StlAPI_Writer()
writer.ASCIIMode = False
writer.Write(s, "models/reference.stl")
