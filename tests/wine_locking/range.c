#include <windows.h>
#include <stdio.h>
int main(int c,char**v){
 HANDLE h=CreateFileA(v[1],GENERIC_READ|GENERIC_WRITE,3,0,OPEN_ALWAYS,0,0);
 int ok=LockFile(h,0,0,10,0);
 printf("%s byte-range lock: %s\n",v[2],ok?"GRANTED":"DENIED");fflush(stdout);
 if(ok&&v[2][0]=='h')Sleep(12000);
 return 0;}
