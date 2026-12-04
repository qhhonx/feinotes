import init,{BrotliDecStream,BrotliStreamResultCode} from './vendor/brotli-dec-wasm/brotli_dec_wasm.js';

export async function brotliDecoder(){
  await init();
  const decoder=new BrotliDecStream();
  let complete=false;
  return new TransformStream({
    transform(chunk,controller){
      if(complete){
        if(chunk.byteLength)throw new Error('Unexpected bytes after the Brotli stream');
        return;
      }
      let offset=0;
      let code;
      try{
        do{
          const result=decoder.dec(chunk.subarray(offset),64*1024);
          try{
            offset+=result.input_offset;
            code=result.code;
            const output=result.buf;
            if(output.byteLength)controller.enqueue(output);
          }finally{
            result.free();
          }
        }while(code===BrotliStreamResultCode.NeedsMoreOutput);
        if(offset!==chunk.byteLength)throw new Error('Incomplete Brotli input consumption');
        complete=code===BrotliStreamResultCode.ResultSuccess;
        if(complete)decoder.free();
      }catch(error){
        if(!complete)decoder.free();
        throw error;
      }
    },
    flush(){
      if(complete)return;
      decoder.free();
      throw new Error('Truncated Brotli stream');
    },
  });
}
