package main
import ("bytes";"fmt";"math/big";"runtime";"time";"os"
 "github.com/consensys/gnark-crypto/ecc";"github.com/consensys/gnark/backend/plonk";"github.com/consensys/gnark/frontend";"github.com/consensys/gnark/frontend/cs/scs";"github.com/consensys/gnark/test/unsafekzg";"github.com/consensys/gnark/logger";"github.com/rs/zerolog"
 "github.com/consensys/gnark/std/permutation/poseidon2")
// An AGC-SHAPED circuit: same count of Poseidon2 t=4 permutations, 64-bit range checks and byte decompositions as circuits/payment. Cost only.
type C struct{ S frontend.Variable; A frontend.Variable; Out frontend.Variable `gnark:",public"` }
var perms, ranges, bytesN int
func (c *C) Define(api frontend.API) error {
 h,err:=poseidon2.NewPoseidon2FromParameters(api,3,8,56); if err!=nil {return err}
 v:=c.S
 for i:=0;i<perms;i++ { st:=[]frontend.Variable{v,c.A,frontend.Variable(i)}; if err:=h.Permutation(st);err!=nil{return err}; v=st[0] }
 for i:=0;i<ranges;i++ { api.ToBinary(c.A,64) }
 for i:=0;i<bytesN;i++ { api.ToBinary(c.A,8) }
 api.AssertIsDifferent(v,c.Out); return nil }
func main(){ logger.Set(zerolog.Nop()); _=os.Args
 f:=ecc.BN254.ScalarField()
 for _,sh:=range [][3]int{{1,0,0},{60,20,240},{112,30,240}} { perms,ranges,bytesN=sh[0],sh[1],sh[2]
  ccs,err:=frontend.Compile(f,scs.NewBuilder,&C{}); if err!=nil {panic(err)}
  srs,lag,err:=unsafekzg.NewSRS(ccs); if err!=nil {panic(err)}
  pk,vk,err:=plonk.Setup(ccs,srs,lag); if err!=nil {panic(err)}
  w,_:=frontend.NewWitness(&C{S:big.NewInt(3),A:big.NewInt(5),Out:big.NewInt(7)},f); pub,_:=w.Public()
  var ps,vs []time.Duration; var sz int; var ms runtime.MemStats
  for r:=0;r<3;r++ { t:=time.Now(); proof,err:=plonk.Prove(ccs,pk,w); if err!=nil{panic(err)}; ps=append(ps,time.Since(t)); t=time.Now(); if err:=plonk.Verify(proof,vk,pub);err!=nil{panic(err)}; vs=append(vs,time.Since(t)); var b bytes.Buffer; proof.WriteTo(&b); sz=b.Len() }
  runtime.ReadMemStats(&ms)
  fmt.Printf("perms=%d ranges=%d bytes=%d constraints=%d proof=%d B prove=%v verify=%v heapSys=%dMB\n",perms,ranges,bytesN,ccs.GetNbConstraints(),sz,ps,vs,ms.HeapSys>>20)
 }
 _=new(big.Int)
}
