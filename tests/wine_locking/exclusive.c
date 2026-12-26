#include <windows.h>
#include <stdio.h>
int main(int c,char**v){ // v1=file v2=mode(hold|try)
 HANDLE h=CreateFileA(v[1],GENERIC_READ|GENERIC_WRITE,0,0,OPEN_ALWAYS,0,0);
 printf("%s exclusive open: %s (%lu)\n",v[2],h==INVALID_HANDLE_VALUE?"DENIED":"GRANTED",GetLastError());fflush(stdout);
 if(h!=INVALID_HANDLE_VALUE&&v[2][0]=='h')Sleep(12000);
 return 0;}
